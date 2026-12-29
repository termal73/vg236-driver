//! Lectura y corrección del EDID, la ficha con la que el monitor se presenta a la gráfica.

pub const NAME: &str = "ASUS VG236H";
const HEADER: [u8; 8] = [0, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0];

pub struct Edid([u8; 128]);

/// Límites de barrido que declara el monitor.
#[derive(Debug, PartialEq)]
pub struct Range {
    pub v_min: u8,
    pub v_max: u8,
    pub h_min: u8,
    pub h_max: u8,
}

/// Coordenadas CIE xy.
pub type Xy = (f64, f64);

pub struct Color {
    pub red: Xy,
    pub green: Xy,
    pub blue: Xy,
    pub white: Xy,
    pub gamma: f64,
}

impl Edid {
    pub fn parse(raw: &[u8]) -> Result<Self, String> {
        let base: [u8; 128] = raw.get(..128).and_then(|b| b.try_into().ok()).ok_or("El EDID está incompleto.")?;
        if base[..8] != HEADER || base.iter().fold(0u8, |a, b| a.wrapping_add(*b)) != 0 {
            return Err("El EDID está dañado.".into());
        }
        // ACI + 23F7
        if base[8..12] != [0x04, 0x69, 0xF7, 0x23] {
            return Err("El EDID no es de un ASUS VG236.".into());
        }
        let edid = Self(base);
        let (w, h) = edid.native();
        let c = edid.color();
        // Área del triángulo de primarios: si es casi nula, no hay perfil de color posible.
        let area = (c.green.0 - c.red.0) * (c.blue.1 - c.red.1) - (c.blue.0 - c.red.0) * (c.green.1 - c.red.1);
        if w == 0 || h == 0 || area.abs() < 0.01 || [c.red, c.green, c.blue, c.white].iter().any(|p| p.1 == 0.0) {
            return Err("El EDID trae una resolución o unos colores imposibles.".into());
        }
        Ok(edid)
    }

    fn descriptor(&self, tag: u8) -> Option<usize> {
        [54, 72, 90, 108].into_iter().find(|&o| self.0[o..o + 3] == [0, 0, 0] && self.0[o + 3] == tag)
    }

    pub fn range(&self) -> Result<Range, String> {
        let o = self.descriptor(0xFD).ok_or("El EDID no indica los límites de barrido.")?;
        let [v_min, v_max, h_min, h_max] = self.0[o + 5..o + 9] else { unreachable!() };
        Ok(Range { v_min, v_max, h_min, h_max })
    }

    /// Resolución nativa: la del primer modo detallado.
    pub fn native(&self) -> (u16, u16) {
        let d = &self.0[54..72];
        (d[2] as u16 | (d[4] as u16 & 0xF0) << 4, d[5] as u16 | (d[7] as u16 & 0xF0) << 4)
    }

    pub fn color(&self) -> Color {
        let b = &self.0;
        let c = |hi: usize, lo: usize, shift: u8| ((b[hi] as u16) << 2 | (b[lo] >> shift & 3) as u16) as f64 / 1024.0;
        Color {
            red: (c(27, 25, 6), c(28, 25, 4)),
            green: (c(29, 25, 2), c(30, 25, 0)),
            blue: (c(31, 26, 6), c(32, 26, 4)),
            white: (c(33, 26, 2), c(34, 26, 0)),
            gamma: if b[23] == 0xFF { 2.2 } else { (b[23] as f64 + 100.0) / 100.0 },
        }
    }

    /// El mismo EDID sin el bloque de televisor (CEA-861), que es lo que hace que la gráfica mande RGB limitado
    /// (16-235), y con el nombre completo del modelo. Aplicarlo dos veces da el mismo resultado.
    pub fn corrected(&self) -> [u8; 128] {
        let mut b = self.0;
        if let Some(o) = self.descriptor(0xFC) {
            let text = &mut b[o + 5..o + 18];
            text.fill(b' ');
            text[..NAME.len()].copy_from_slice(NAME.as_bytes());
            text[NAME.len()] = b'\n';
        }
        b[126] = 0;
        b[127] = 0;
        b[127] = b.iter().fold(0u8, |a, x| a.wrapping_sub(*x));
        b
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Bloque base leído del monitor, con el número de serie borrado.
    pub fn sample() -> Vec<u8> {
        let hex = "00FFFFFFFFFFFF000469F723000000000115010380331D78EEC965A4564B9D25\
                   125054B7EF0081C0814081809500B300010101010101023A801871382D40582C\
                   4500FD1E1100001E000000FD00325518 5C10000A202020202020000000FC0041\
                   5355532056473233360A2020000000FF003030303030303030303030300A0100";
        let hex: String = hex.chars().filter(|c| !c.is_whitespace()).collect();
        let mut b: Vec<u8> = (0..128).map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).unwrap()).collect();
        b[127] = b[..127].iter().fold(0u8, |a, x| a.wrapping_sub(*x));
        b
    }

    #[test]
    fn reads_the_monitor() {
        let e = Edid::parse(&sample()).unwrap();
        assert_eq!(e.native(), (1920, 1080));
        assert_eq!(e.range().unwrap(), Range { v_min: 50, v_max: 85, h_min: 24, h_max: 92 });
        let c = e.color();
        assert!((c.white.0 - 0.3125).abs() < 0.002 && (c.white.1 - 0.329).abs() < 0.002);
        assert!((c.red.0 - 0.64).abs() < 0.01 && (c.gamma - 2.2).abs() < 1e-9);
    }

    #[test]
    fn corrected_is_valid_and_stable() {
        let once = Edid::parse(&sample()).unwrap().corrected();
        let again = Edid::parse(&once).unwrap();
        assert_eq!(once[126], 0);
        assert!(once.windows(NAME.len()).any(|w| w == NAME.as_bytes()));
        assert_eq!(again.corrected(), once);
        assert_eq!(again.native(), (1920, 1080));
    }

    #[test]
    fn rejects_other_or_damaged() {
        let mut b = sample();
        b[40] ^= 1;
        assert!(Edid::parse(&b).is_err());
        let mut aoc = sample();
        aoc[8] = 5;
        aoc[127] = aoc[127].wrapping_sub(1);
        assert!(Edid::parse(&aoc).is_err());
        assert!(Edid::parse(&[]).is_err());
        let mut no_color = sample();
        no_color[25..35].fill(0);
        no_color[127] = no_color[..127].iter().fold(0u8, |a, x| a.wrapping_sub(*x));
        assert!(Edid::parse(&no_color).is_err());
    }
}
