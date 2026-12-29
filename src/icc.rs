//! Perfil de color ICC v2 calculado con los primarios, el blanco y la gamma que declara el monitor.
use crate::edid::{Color, NAME, Xy};

type M3 = [[f64; 3]; 3];
const D50: [f64; 3] = [0.9642, 1.0, 0.8249];
const BRADFORD: M3 = [[0.8951, 0.2664, -0.1614], [-0.7502, 1.7135, 0.0367], [0.0389, -0.0685, 1.0296]];

fn xyz((x, y): Xy) -> [f64; 3] {
    [x / y, 1.0, (1.0 - x - y) / y]
}

fn apply(m: &M3, v: [f64; 3]) -> [f64; 3] {
    m.map(|r| r[0] * v[0] + r[1] * v[1] + r[2] * v[2])
}

fn invert(m: &M3) -> M3 {
    let c = |r: usize, k: usize| {
        let (a, b, d, e) = ((r + 1) % 3, (r + 2) % 3, (k + 1) % 3, (k + 2) % 3);
        m[a][d] * m[b][e] - m[a][e] * m[b][d]
    };
    let det = (0..3).map(|k| m[0][k] * c(0, k)).sum::<f64>();
    std::array::from_fn(|r| std::array::from_fn(|k| c(k, r) / det))
}

/// Primarios en XYZ, adaptados a D50 como pide el formato.
fn colorants(c: &Color) -> [[f64; 3]; 3] {
    let p = [xyz(c.red), xyz(c.green), xyz(c.blue)];
    let columns: M3 = std::array::from_fn(|r| std::array::from_fn(|k| p[k][r]));
    let scale = apply(&invert(&columns), xyz(c.white));
    let (from, to) = (apply(&BRADFORD, xyz(c.white)), apply(&BRADFORD, D50));
    let back = invert(&BRADFORD);
    std::array::from_fn(|k| {
        let cone = apply(&BRADFORD, p[k].map(|v| v * scale[k]));
        apply(&back, std::array::from_fn(|i| cone[i] * to[i] / from[i]))
    })
}

fn xyz_tag(v: [f64; 3]) -> Vec<u8> {
    let mut t = b"XYZ \0\0\0\0".to_vec();
    v.iter().for_each(|x| t.extend(((x * 65536.0).round() as i32).to_be_bytes()));
    t
}

pub fn profile(c: &Color) -> Vec<u8> {
    let mut desc = b"desc\0\0\0\0".to_vec();
    desc.extend((NAME.len() as u32 + 1).to_be_bytes());
    desc.extend(NAME.as_bytes());
    // Fin del texto y versiones Unicode y Macintosh vacías.
    desc.resize(desc.len() + 1 + 8 + 3 + 67, 0);
    let mut curve = b"curv\0\0\0\0\0\0\0\x01".to_vec();
    curve.extend(((c.gamma * 256.0).round() as u16).to_be_bytes());
    let [r, g, b] = colorants(c);

    let tags: [(&[u8; 4], Vec<u8>); 9] = [
        (b"desc", desc),
        (b"cprt", b"text\0\0\0\0Dominio publico\0".to_vec()),
        (b"wtpt", xyz_tag(xyz(c.white))),
        (b"rXYZ", xyz_tag(r)),
        (b"gXYZ", xyz_tag(g)),
        (b"bXYZ", xyz_tag(b)),
        (b"rTRC", curve.clone()),
        (b"gTRC", curve.clone()),
        (b"bTRC", curve),
    ];

    let mut table = (tags.len() as u32).to_be_bytes().to_vec();
    let mut data = Vec::new();
    let start = 128 + 4 + 12 * tags.len();
    for (sig, body) in &tags {
        table.extend(*sig);
        table.extend(((start + data.len()) as u32).to_be_bytes());
        table.extend((body.len() as u32).to_be_bytes());
        data.extend(body);
        data.resize(data.len().next_multiple_of(4), 0);
    }

    let mut out = vec![0u8; 128];
    out[..4].copy_from_slice(&((start + data.len()) as u32).to_be_bytes());
    out[8..12].copy_from_slice(&[2, 0x20, 0, 0]);
    out[12..24].copy_from_slice(b"mntrRGB XYZ ");
    for (i, v) in [2026u16, 12, 29, 0, 0, 0].iter().enumerate() {
        out[24 + i * 2..26 + i * 2].copy_from_slice(&v.to_be_bytes());
    }
    out[36..40].copy_from_slice(b"acsp");
    out[40..44].copy_from_slice(b"MSFT");
    out[68..80].copy_from_slice(&xyz_tag(D50)[8..]);
    out.extend(table);
    out.extend(data);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edid::{Edid, tests::sample};
    use windows_sys::Win32::UI::ColorSystem::*;

    #[test]
    fn white_maps_to_d50() {
        let k = colorants(&Edid::parse(&sample()).unwrap().color());
        for i in 0..3 {
            assert!((k[0][i] + k[1][i] + k[2][i] - D50[i]).abs() < 1e-4);
        }
    }

    #[test]
    fn windows_accepts_it() {
        let mut bytes = profile(&Edid::parse(&sample()).unwrap().color());
        let p = PROFILE {
            dwType: PROFILE_MEMBUFFER,
            pProfileData: bytes.as_mut_ptr().cast(),
            cbDataSize: bytes.len() as u32,
        };
        let mut valid = 0;
        unsafe {
            let h = OpenColorProfileW(&p, PROFILE_READ, 0, 3);
            assert_ne!(h, 0);
            assert_ne!(IsColorProfileValid(h, &mut valid), 0);
            CloseColorProfile(h);
        }
        assert_ne!(valid, 0);
    }
}
