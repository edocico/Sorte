//! Embedded bundled fonts so wheel labels, emojis, complex scripts and debug overlay
//! render identically on every platform.

use sorte_pickers::{Assets, FontError, FontSource, TextEngine};

const NOTO_SANS: &[u8] = include_bytes!("../../../assets/fonts/NotoSans[wght].ttf");
const NOTO_SANS_MONO: &[u8] = include_bytes!("../../../assets/fonts/NotoSansMono[wght].ttf");
const NOTO_COLOR_EMOJI: &[u8] = include_bytes!("../../../assets/fonts/Noto-COLRv1.ttf");
const NOTO_ARABIC: &[u8] = include_bytes!("../../../assets/fonts/NotoSansArabic[wght].ttf");
const NOTO_BENGALI: &[u8] = include_bytes!("../../../assets/fonts/NotoSansBengali[wght].ttf");
const NOTO_DEVANAGARI: &[u8] = include_bytes!("../../../assets/fonts/NotoSansDevanagari[wght].ttf");
const NOTO_HEBREW: &[u8] = include_bytes!("../../../assets/fonts/NotoSansHebrew[wght].ttf");
const NOTO_THAI: &[u8] = include_bytes!("../../../assets/fonts/NotoSansThai[wght].ttf");

/// Builds [`Assets`] loaded with all bundled Noto families.
pub fn bundled_assets() -> Result<Assets, FontError> {
    let text = TextEngine::new([
        FontSource::Embedded(NOTO_SANS),
        FontSource::Embedded(NOTO_SANS_MONO),
        FontSource::Embedded(NOTO_COLOR_EMOJI),
        FontSource::Embedded(NOTO_ARABIC),
        FontSource::Embedded(NOTO_BENGALI),
        FontSource::Embedded(NOTO_DEVANAGARI),
        FontSource::Embedded(NOTO_HEBREW),
        FontSource::Embedded(NOTO_THAI),
    ])?;
    Ok(Assets { text })
}
