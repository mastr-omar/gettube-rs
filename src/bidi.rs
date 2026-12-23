use eframe::egui;
use std::fs;
use unicode_bidi::BidiInfo;

#[derive(Default)]
pub struct LoadedScripts {
    pub arabic: bool,
    pub cjk: bool,
}

pub fn is_arabic_char(c: char) -> bool {
    matches!(c, '\u{0600}'..='\u{06FF}' | '\u{0750}'..='\u{077F}' | '\u{08A0}'..='\u{08FF}')
}

fn is_arabic_diacritic(c: char) -> bool {
    matches!(c, '\u{064B}'..='\u{065F}' | '\u{0670}' | '\u{06D6}'..='\u{06ED}')
}

pub fn is_cjk_char(c: char) -> bool {
    matches!(
        c,
        '\u{4E00}'..='\u{9FFF}' | '\u{3040}'..='\u{30FF}' | '\u{AC00}'..='\u{D7AF}'
    )
}

fn arabic_forms(c: char) -> Option<(char, char, char, char)> {
    match c {
        '\u{0621}' => Some(('\u{FE80}', '\0', '\0', '\0')),
        '\u{0622}' => Some(('\u{FE81}', '\u{FE82}', '\0', '\0')),
        '\u{0623}' => Some(('\u{FE83}', '\u{FE84}', '\0', '\0')),
        '\u{0624}' => Some(('\u{FE85}', '\u{FE86}', '\0', '\0')),
        '\u{0625}' => Some(('\u{FE87}', '\u{FE88}', '\0', '\0')),
        '\u{0626}' => Some(('\u{FE89}', '\u{FE8A}', '\u{FE8B}', '\u{FE8C}')),
        '\u{0627}' => Some(('\u{FE8D}', '\u{FE8E}', '\0', '\0')),
        '\u{0628}' => Some(('\u{FE8F}', '\u{FE90}', '\u{FE91}', '\u{FE92}')),
        '\u{0629}' => Some(('\u{FE93}', '\u{FE94}', '\0', '\0')),
        '\u{062A}' => Some(('\u{FE95}', '\u{FE96}', '\u{FE97}', '\u{FE98}')),
        '\u{062B}' => Some(('\u{FE99}', '\u{FE9A}', '\u{FE9B}', '\u{FE9C}')),
        '\u{062C}' => Some(('\u{FE9D}', '\u{FE9E}', '\u{FE9F}', '\u{FEA0}')),
        '\u{062D}' => Some(('\u{FEA1}', '\u{FEA2}', '\u{FEA3}', '\u{FEA4}')),
        '\u{062E}' => Some(('\u{FEA5}', '\u{FEA6}', '\u{FEA7}', '\u{FEA8}')),
        '\u{062F}' => Some(('\u{FEA9}', '\u{FEAA}', '\0', '\0')),
        '\u{0630}' => Some(('\u{FEAB}', '\u{FEAC}', '\0', '\0')),
        '\u{0631}' => Some(('\u{FEAD}', '\u{FEAE}', '\0', '\0')),
        '\u{0632}' => Some(('\u{FEAF}', '\u{FEB0}', '\0', '\0')),
        '\u{0633}' => Some(('\u{FEB1}', '\u{FEB2}', '\u{FEB3}', '\u{FEB4}')),
        '\u{0634}' => Some(('\u{FEB5}', '\u{FEB6}', '\u{FEB7}', '\u{FEB8}')),
        '\u{0635}' => Some(('\u{FEB9}', '\u{FEBA}', '\u{FEBB}', '\u{FEBC}')),
        '\u{0636}' => Some(('\u{FEBD}', '\u{FEBE}', '\u{FEBF}', '\u{FEC0}')),
        '\u{0637}' => Some(('\u{FEC1}', '\u{FEC2}', '\u{FEC3}', '\u{FEC4}')),
        '\u{0638}' => Some(('\u{FEC5}', '\u{FEC6}', '\u{FEC7}', '\u{FEC8}')),
        '\u{0639}' => Some(('\u{FEC9}', '\u{FECA}', '\u{FECB}', '\u{FECC}')),
        '\u{063A}' => Some(('\u{FECD}', '\u{FECE}', '\u{FECF}', '\u{FED0}')),
        '\u{0641}' => Some(('\u{FED1}', '\u{FED2}', '\u{FED3}', '\u{FED4}')),
        '\u{0642}' => Some(('\u{FED5}', '\u{FED6}', '\u{FED7}', '\u{FED8}')),
        '\u{0643}' => Some(('\u{FED9}', '\u{FEDA}', '\u{FEDB}', '\u{FEDC}')),
        '\u{0644}' => Some(('\u{FEDD}', '\u{FEDE}', '\u{FEDF}', '\u{FEE0}')),
        '\u{0645}' => Some(('\u{FEE1}', '\u{FEE2}', '\u{FEE3}', '\u{FEE4}')),
        '\u{0646}' => Some(('\u{FEE5}', '\u{FEE6}', '\u{FEE7}', '\u{FEE8}')),
        '\u{0647}' => Some(('\u{FEE9}', '\u{FEEA}', '\u{FEEB}', '\u{FEEC}')),
        '\u{0648}' => Some(('\u{FEED}', '\u{FEEE}', '\0', '\0')),
        '\u{0649}' => Some(('\u{FEEF}', '\u{FEF0}', '\0', '\0')),
        '\u{064A}' => Some(('\u{FEF1}', '\u{FEF2}', '\u{FEF3}', '\u{FEF4}')),
        _ => None,
    }
}

fn connects_left(c: char) -> bool {
    c == '\u{0640}' || arabic_forms(c).map(|f| f.2 != '\0').unwrap_or(false)
}

fn connects_right(c: char) -> bool {
    c == '\u{0640}' || arabic_forms(c).map(|f| f.1 != '\0').unwrap_or(false)
}

pub fn reshape_arabic(input: &str) -> String {
    let chars: Vec<char> = input.chars().filter(|&c| !is_arabic_diacritic(c)).collect();
    let len = chars.len();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;

    while i < len {
        let cur = chars[i];
        let prev_connects = i > 0 && connects_left(chars[i - 1]);

        if cur == '\u{0644}' && i + 1 < len {
            let lig = match chars[i + 1] {
                '\u{0622}' => Some(('\u{FEF5}', '\u{FEF6}')),
                '\u{0623}' => Some(('\u{FEF7}', '\u{FEF8}')),
                '\u{0625}' => Some(('\u{FEF9}', '\u{FEFA}')),
                '\u{0627}' => Some(('\u{FEFB}', '\u{FEFC}')),
                _ => None,
            };
            if let Some((iso, fin)) = lig {
                out.push(if prev_connects { fin } else { iso });
                i += 2;
                continue;
            }
        }

        if let Some((iso, fin, ini, med)) = arabic_forms(cur) {
            let next_connects = i + 1 < len && connects_right(chars[i + 1]);
            let shaped = match (prev_connects && fin != '\0', next_connects && ini != '\0') {
                (true, true) if med != '\0' => med,
                (true, _) => fin,
                (false, true) => ini,
                (false, false) => iso,
            };
            out.push(shaped);
        } else {
            out.push(cur);
        }
        i += 1;
    }
    out
}

pub fn format_display_text(text: &str) -> String {
    if !text.chars().any(is_arabic_char) {
        return text.to_string();
    }
    let reshaped = reshape_arabic(text);
    let bidi = BidiInfo::new(&reshaped, None);
    let mut out = String::with_capacity(reshaped.len());
    for (i, para) in bidi.paragraphs.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let line = para.range.clone();
        out.push_str(&bidi.reorder_line(para, line));
    }
    out
}

pub fn init_base_fonts(ctx: &egui::Context) -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    let base_candidates = [
        "C:\\Windows\\Fonts\\segoeui.ttf",
        "C:\\Windows\\Fonts\\arial.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/noto/NotoSans-Regular.ttf",
    ];

    for path in base_candidates {
        if let Ok(bytes) = fs::read(path) {
            fonts
                .font_data
                .insert("os_base".to_owned(), egui::FontData::from_owned(bytes));
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .push("os_base".to_owned());
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .push("os_base".to_owned());
            ctx.set_fonts(fonts.clone());
            break;
        }
    }
    fonts
}

pub fn ensure_fonts_for_text(
    ctx: &egui::Context,
    fonts: &mut egui::FontDefinitions,
    loaded: &mut LoadedScripts,
    text: &str,
) {
    let mut changed = false;

    if !loaded.arabic && text.chars().any(is_arabic_char) {
        let candidates = [
            "C:\\Windows\\Fonts\\arial.ttf",
            "C:\\Windows\\Fonts\\segoeui.ttf",
            "/usr/share/fonts/noto/NotoSansArabic-Regular.ttf",
            "/usr/share/fonts/truetype/noto/NotoSansArabic-Regular.ttf",
            "/usr/share/fonts/TTF/DejaVuSans.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        ];
        for path in candidates {
            if let Ok(bytes) = fs::read(path) {
                fonts
                    .font_data
                    .insert("lazy_arabic".to_owned(), egui::FontData::from_owned(bytes));
                fonts
                    .families
                    .entry(egui::FontFamily::Proportional)
                    .or_default()
                    .push("lazy_arabic".to_owned());
                fonts
                    .families
                    .entry(egui::FontFamily::Monospace)
                    .or_default()
                    .push("lazy_arabic".to_owned());
                changed = true;
                break;
            }
        }
        loaded.arabic = true;
    }

    if !loaded.cjk && text.chars().any(is_cjk_char) {
        let candidates = [
            "C:\\Windows\\Fonts\\msyh.ttc",
            "C:\\Windows\\Fonts\\msgothic.ttc",
            "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        ];
        for path in candidates {
            if let Ok(bytes) = fs::read(path) {
                fonts
                    .font_data
                    .insert("lazy_cjk".to_owned(), egui::FontData::from_owned(bytes));
                fonts
                    .families
                    .entry(egui::FontFamily::Proportional)
                    .or_default()
                    .push("lazy_cjk".to_owned());
                changed = true;
                break;
            }
        }
        loaded.cjk = true;
    }

    if changed {
        ctx.set_fonts(fonts.clone());
    }
}
