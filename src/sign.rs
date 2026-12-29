//! Catálogo y firma. Cada paquete se firma con un certificado nuevo cuya clave privada solo existe en la memoria de este
//! proceso, así que nadie puede firmar otra cosa con el certificado que queda como fiable en el equipo.
use crate::win::{check, check_hr, last_error, wide};
use std::{path::Path, ptr};
use windows_sys::Win32::{
    Security::Cryptography::{Catalog::*, *},
    System::SystemInformation::GetSystemTime,
};

pub const SUBJECT: &str = "VG236 Driver (firma local)";

unsafe extern "system" fn cdf_error(area: u32, code: u32, _line: *const u16) {
    eprintln!("Catálogo: aviso {area:#x}/{code:#x}");
}

/// Crea el catálogo que describe el archivo CDF. Las rutas del CDF son relativas a `dir`.
pub fn catalog(dir: &Path, cdf: &str) -> Result<(), String> {
    let before = std::env::current_dir().map_err(|e| e.to_string())?;
    std::env::set_current_dir(dir).map_err(|e| e.to_string())?;
    let done = unsafe { build_catalog(cdf) };
    std::env::set_current_dir(before).map_err(|e| e.to_string())?;
    done
}

unsafe fn build_catalog(cdf: &str) -> Result<(), String> {
    unsafe {
        let h = CryptCATCDFOpen(wide(cdf).as_ptr(), Some(cdf_error));
        if h.is_null() {
            return Err(last_error("No puedo crear el catálogo"));
        }
        let mut attr = ptr::null_mut();
        loop {
            attr = CryptCATCDFEnumCatAttributes(h, attr, Some(cdf_error));
            if attr.is_null() {
                break;
            }
        }
        let (mut tag, mut files) = (ptr::null_mut(), 0);
        let mut member: *const CRYPTCATMEMBER = ptr::null();
        loop {
            tag = CryptCATCDFEnumMembersByCDFTagEx(h, tag, Some(cdf_error), &raw mut member as _, 0, ptr::null());
            if tag.is_null() {
                break;
            }
            files += 1;
            let mut attr: *mut CRYPTCATATTRIBUTE = ptr::null_mut();
            loop {
                attr = CryptCATCDFEnumAttributesWithCDFTag(h, tag, member, attr, Some(cdf_error));
                if attr.is_null() {
                    break;
                }
            }
        }
        check(CryptCATCDFClose(h), "No puedo guardar el catálogo")?;
        if files == 2 { Ok(()) } else { Err(format!("El catálogo tiene {files} archivos en vez de 2.")) }
    }
}

struct Key(NCRYPT_KEY_HANDLE);
impl Drop for Key {
    fn drop(&mut self) {
        // Al liberarla desaparece: nunca se ha guardado en disco.
        unsafe { NCryptFreeObject(self.0) };
    }
}

struct Cert(*mut CERT_CONTEXT);
impl Drop for Cert {
    fn drop(&mut self) {
        unsafe { CertFreeCertificateContext(self.0) };
    }
}

/// Firma `file` y devuelve el certificado (DER).
pub fn sign(file: &Path) -> Result<Vec<u8>, String> {
    unsafe {
        let mut provider = 0;
        check_hr(NCryptOpenStorageProvider(&mut provider, MS_KEY_STORAGE_PROVIDER, 0), "Almacén de claves")?;
        let mut handle = 0;
        // Sin nombre, la clave es temporal: no llega al almacén del usuario, donde otro programa suyo podría usarla.
        let made = NCryptCreatePersistedKey(provider, &mut handle, NCRYPT_RSA_ALGORITHM, ptr::null(), 0, 0);
        NCryptFreeObject(provider);
        check_hr(made, "No puedo crear la clave")?;
        let key = Key(handle);
        let bits = 3072u32.to_le_bytes();
        check_hr(NCryptSetProperty(key.0, NCRYPT_LENGTH_PROPERTY, bits.as_ptr(), 4, 0), "Tamaño de la clave")?;
        check_hr(NCryptFinalizeKey(key.0, 0), "No puedo crear la clave")?;
        let cert = self_signed(&key)?;
        sign_with(file, &cert)?;
        let c = &*cert.0;
        Ok(std::slice::from_raw_parts(c.pbCertEncoded, c.cbCertEncoded as usize).to_vec())
    }
}

unsafe fn self_signed(key: &Key) -> Result<Cert, String> {
    unsafe {
        let text = wide(format!("CN=\"{SUBJECT}\""));
        let (mut name, mut len) = ([0u8; 256], 256);
        let ok = CertStrToNameW(
            X509_ASN_ENCODING,
            text.as_ptr(),
            CERT_X500_NAME_STR,
            ptr::null(),
            name.as_mut_ptr(),
            &mut len,
            ptr::null_mut(),
        );
        check(ok, "Nombre del certificado")?;
        let subject = CRYPT_INTEGER_BLOB { cbData: len, pbData: name.as_mut_ptr() };

        // Solo sirve para firmar código y no puede emitir otros certificados.
        let mut constraints = [0x30u8, 0x00];
        let mut key_usage = [0x03u8, 0x02, 0x07, 0x80];
        let mut code_signing = [0x30u8, 0x0A, 0x06, 0x08, 0x2B, 0x06, 0x01, 0x05, 0x05, 0x07, 0x03, 0x03];
        let ext = |oid: windows_sys::core::PCSTR, value: &mut [u8]| CERT_EXTENSION {
            pszObjId: oid as _,
            fCritical: 1,
            Value: CRYPT_INTEGER_BLOB { cbData: value.len() as u32, pbData: value.as_mut_ptr() },
        };
        let mut list = [
            ext(szOID_BASIC_CONSTRAINTS2, &mut constraints),
            ext(szOID_KEY_USAGE, &mut key_usage),
            ext(szOID_ENHANCED_KEY_USAGE, &mut code_signing),
        ];
        let extensions = CERT_EXTENSIONS { cExtension: list.len() as u32, rgExtension: list.as_mut_ptr() };
        let algorithm = CRYPT_ALGORITHM_IDENTIFIER { pszObjId: szOID_RSA_SHA256RSA as _, ..Default::default() };
        let mut end = std::mem::zeroed();
        GetSystemTime(&mut end);
        end.wYear += 10;
        end.wDay = end.wDay.min(28);
        let flags = CERT_CREATE_SELFSIGN_NO_KEY_INFO;
        let none = ptr::null();
        let cert =
            CertCreateSelfSignCertificate(key.0, &subject, flags, none, &algorithm, ptr::null(), &end, &extensions);
        if cert.is_null() {
            return Err(last_error("No puedo crear el certificado"));
        }
        let cert = Cert(cert);
        // Une la clave al certificado solo en memoria; quien la libera es `Key`.
        let context = CERT_KEY_CONTEXT {
            cbSize: size_of::<CERT_KEY_CONTEXT>() as u32,
            Anonymous: CERT_KEY_CONTEXT_0 { hNCryptKey: key.0 },
            dwKeySpec: CERT_NCRYPT_KEY_SPEC,
        };
        let set = CertSetCertificateContextProperty(
            cert.0,
            CERT_KEY_CONTEXT_PROP_ID,
            CERT_STORE_NO_CRYPT_RELEASE_FLAG,
            (&raw const context).cast(),
        );
        check(set, "No puedo preparar la firma")?;
        Ok(cert)
    }
}

unsafe fn sign_with(file: &Path, cert: &Cert) -> Result<(), String> {
    fn size<T>(_: &T) -> u32 {
        size_of::<T>() as u32
    }
    unsafe {
        let path = wide(file);
        let mut index = 0;
        let mut info = SIGNER_FILE_INFO { pwszFileName: path.as_ptr(), ..Default::default() };
        info.cbSize = size(&info);
        let mut subject = SIGNER_SUBJECT_INFO {
            pdwIndex: &mut index,
            dwSubjectChoice: SIGNER_SUBJECT_FILE,
            Anonymous: SIGNER_SUBJECT_INFO_0 { pSignerFileInfo: &mut info },
            ..Default::default()
        };
        subject.cbSize = size(&subject);
        let mut store = SIGNER_CERT_STORE_INFO {
            pSigningCert: cert.0,
            dwCertPolicy: SIGNER_CERT_POLICY_CHAIN,
            ..Default::default()
        };
        store.cbSize = size(&store);
        let mut signer = SIGNER_CERT {
            dwCertChoice: SIGNER_CERT_STORE,
            Anonymous: SIGNER_CERT_0 { pCertStoreInfo: &mut store },
            ..Default::default()
        };
        signer.cbSize = size(&signer);
        let mut signature =
            SIGNER_SIGNATURE_INFO { algidHash: CALG_SHA_256, dwAttrChoice: SIGNER_NO_ATTR, ..Default::default() };
        signature.cbSize = size(&signature);
        let hr = SignerSign(&subject, &signer, &signature, ptr::null(), ptr::null(), ptr::null(), ptr::null());
        check_hr(hr, "No puedo firmar el catálogo")
    }
}

const STORES: [&str; 2] = ["Root", "TrustedPublisher"];

unsafe fn open_store(name: &str) -> Result<HCERTSTORE, String> {
    let name = wide(name);
    let h =
        unsafe { CertOpenStore(CERT_STORE_PROV_SYSTEM_W, 0, 0, CERT_SYSTEM_STORE_LOCAL_MACHINE, name.as_ptr().cast()) };
    if h.is_null() { Err(last_error("No puedo abrir los certificados del equipo")) } else { Ok(h) }
}

pub fn trust(cert: &[u8]) -> Result<(), String> {
    for name in STORES {
        unsafe {
            let store = open_store(name)?;
            let ok = CertAddEncodedCertificateToStore(
                store,
                X509_ASN_ENCODING,
                cert.as_ptr(),
                cert.len() as u32,
                CERT_STORE_ADD_REPLACE_EXISTING,
                ptr::null_mut(),
            );
            let done = check(ok, "No puedo registrar el certificado");
            CertCloseStore(store, 0);
            done?;
        }
    }
    Ok(())
}

/// Quita del equipo los certificados de este driver que cumplan `remove`.
pub fn untrust(remove: impl Fn(&[u8]) -> bool) -> Result<(), String> {
    let mut result = Ok(());
    for name in STORES {
        // Un fallo en un almacén no impide limpiar el otro.
        result = result.and(unsafe { untrust_in(name, &remove) });
    }
    result
}

unsafe fn untrust_in(name: &str, remove: &impl Fn(&[u8]) -> bool) -> Result<(), String> {
    let subject = wide(SUBJECT);
    let mut result = Ok(());
    unsafe {
        let store = open_store(name)?;
        let mut found: *mut CERT_CONTEXT = ptr::null_mut();
        loop {
            let text = subject.as_ptr().cast();
            found = CertFindCertificateInStore(store, X509_ASN_ENCODING, 0, CERT_FIND_SUBJECT_STR_W, text, found);
            if found.is_null() {
                break;
            }
            let der = std::slice::from_raw_parts((*found).pbCertEncoded, (*found).cbCertEncoded as usize);
            if remove(der) {
                // CertDelete consume su referencia; la duplicada sirve para seguir buscando.
                let copy = CertDuplicateCertificateContext(found);
                result = result.and(check(CertDeleteCertificateFromStore(copy), "No puedo quitar el certificado"));
            }
        }
        CertCloseStore(store, 0);
    }
    result
}
