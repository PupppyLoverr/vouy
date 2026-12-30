use std::alloc::{alloc as std_alloc, dealloc as std_dealloc, Layout};
use std::slice;

// Anti-slop issue bitmask constants (aligned with site/next/src/lib/beta-wasm.ts)
const FLAG_BANNED_FONT: u32 = 1 << 0;      // Inter, Roboto, Poppins, DM Sans, Space Grotesk
const FLAG_BOX_SHADOW: u32 = 1 << 1;       // box-shadow / drop-shadow / shadow-*
const FLAG_BACKDROP_BLUR: u32 = 1 << 2;    // backdrop-blur / backdrop-filter blur
const FLAG_PURPLE_GRADIENT: u32 = 1 << 3;  // purple/violet/indigo AI gradient cliché
const FLAG_AI_BUZZWORDS: u32 = 1 << 4;     // delve, tapestry, seamless, elevate, leverage...
const FLAG_EM_DASH: u32 = 1 << 5;          // U+2014 em dash or &mdash;
const FLAG_LUCIDE_ICONS: u32 = 1 << 6;     // lucide-react / sparkles / brain / wand icons
const FLAG_PULSE_NEON: u32 = 1 << 7;       // animate-pulse / animate-ping / neon glow
const FLAG_GENERIC_COPY: u32 = 1 << 8;     // "Get Started" / "Lorem ipsum"
const FLAG_SLATE_DARK_TINT: u32 = 1 << 9;  // bluish-grey dark canvas (#0f172a, #111827, slate-900)

#[no_mangle]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    if len == 0 {
        return std::ptr::null_mut();
    }
    match Layout::from_size_align(len, 1) {
        Ok(layout) => unsafe { std_alloc(layout) },
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "C" fn dealloc(ptr: *mut u8, len: usize) {
    if ptr.is_null() || len == 0 {
        return;
    }
    if let Ok(layout) = Layout::from_size_align(len, 1) {
        unsafe { std_dealloc(ptr, layout) };
    }
}

#[inline]
fn to_lower(b: u8) -> u8 {
    if b.is_ascii_uppercase() {
        b + 32
    } else {
        b
    }
}

#[inline]
fn is_ident(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'-'
}

fn contains_ci(hay: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || needle.len() > hay.len() {
        return false;
    }
    let first = to_lower(needle[0]);
    let limit = hay.len() - needle.len();
    for i in 0..=limit {
        if to_lower(hay[i]) != first {
            continue;
        }
        let mut matched = true;
        for j in 1..needle.len() {
            if to_lower(hay[i + j]) != to_lower(needle[j]) {
                matched = false;
                break;
            }
        }
        if matched {
            return true;
        }
    }
    false
}

/// Case-insensitive word-boundary match so "inter" doesn't match "interface".
fn contains_word_ci(hay: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || needle.len() > hay.len() {
        return false;
    }
    let first = to_lower(needle[0]);
    let limit = hay.len() - needle.len();
    for i in 0..=limit {
        if to_lower(hay[i]) != first {
            continue;
        }
        let before_ok = i == 0 || !is_ident(hay[i - 1]);
        if !before_ok {
            continue;
        }
        let end = i + needle.len();
        let after_ok = end == hay.len() || !is_ident(hay[end]);
        if !after_ok {
            continue;
        }
        let mut matched = true;
        for j in 1..needle.len() {
            if to_lower(hay[i + j]) != to_lower(needle[j]) {
                matched = false;
                break;
            }
        }
        if matched {
            return true;
        }
    }
    false
}

/// Checks if a banned font appears in a CSS/HTML/TSX font declaration context.
fn has_banned_font(hay: &[u8]) -> bool {
    // Unambiguous multi-word or distinct font names anywhere
    if contains_ci(hay, b"dm sans")
        || contains_ci(hay, b"space grotesk")
        || contains_word_ci(hay, b"roboto")
        || contains_word_ci(hay, b"poppins")
        || contains_ci(hay, b"family=inter")
        || contains_ci(hay, b"'inter'")
        || contains_ci(hay, b"\"inter\"")
        || contains_ci(hay, b"font-inter")
    {
        return true;
    }
    // Check `font-family: ... Inter`
    let key = b"font-family";
    if hay.len() >= key.len() {
        let limit = hay.len() - key.len();
        for i in 0..=limit {
            let mut ok = true;
            for j in 0..key.len() {
                if to_lower(hay[i + j]) != key[j] {
                    ok = false;
                    break;
                }
            }
            if ok {
                let end = (i + 120).min(hay.len());
                let slice = &hay[i..end];
                // Stop at ';' or newline so we only inspect that declaration
                let mut stop = slice.len();
                for (k, &b) in slice.iter().enumerate() {
                    if b == b';' || b == b'\n' || b == b'}' {
                        stop = k;
                        break;
                    }
                }
                if contains_word_ci(&slice[..stop], b"inter") {
                    return true;
                }
            }
        }
    }
    false
}

/// Checks for active box-shadow / drop-shadow / Tailwind shadow utilities (ignoring `none`).
fn has_box_shadow(hay: &[u8]) -> bool {
    let key = b"box-shadow";
    if hay.len() >= key.len() {
        let limit = hay.len() - key.len();
        for i in 0..=limit {
            let mut ok = true;
            for j in 0..key.len() {
                if to_lower(hay[i + j]) != key[j] {
                    ok = false;
                    break;
                }
            }
            if ok {
                let end = (i + 48).min(hay.len());
                let after = &hay[i + key.len()..end];
                let mut stop = after.len();
                for (k, &b) in after.iter().enumerate() {
                    if b == b';' || b == b'\n' || b == b'}' || b == b',' {
                        stop = k;
                        break;
                    }
                }
                let val = &after[..stop];
                if !contains_word_ci(val, b"none") {
                    return true;
                }
            }
        }
    }
    contains_ci(hay, b"drop-shadow(")
        || contains_word_ci(hay, b"shadow-sm")
        || contains_word_ci(hay, b"shadow-md")
        || contains_word_ci(hay, b"shadow-lg")
        || contains_word_ci(hay, b"shadow-xl")
        || contains_word_ci(hay, b"shadow-2xl")
}

/// Checks for backdrop-blur / backdrop-filter blur usage (ignoring `none`).
fn has_backdrop_blur(hay: &[u8]) -> bool {
    if contains_ci(hay, b"backdrop-blur") && !contains_ci(hay, b"backdrop-blur-none") {
        return true;
    }
    let key = b"backdrop-filter";
    if hay.len() >= key.len() {
        let limit = hay.len() - key.len();
        for i in 0..=limit {
            let mut ok = true;
            for j in 0..key.len() {
                if to_lower(hay[i + j]) != key[j] {
                    ok = false;
                    break;
                }
            }
            if ok {
                let end = (i + 48).min(hay.len());
                let after = &hay[i + key.len()..end];
                if contains_ci(after, b"blur(") {
                    return true;
                }
            }
        }
    }
    false
}

/// Checks for clichéd purple/violet/indigo gradients.
fn has_purple_gradient(hay: &[u8]) -> bool {
    let has_grad = contains_ci(hay, b"linear-gradient")
        || contains_ci(hay, b"radial-gradient")
        || contains_ci(hay, b"conic-gradient")
        || contains_ci(hay, b"bg-gradient");
    if has_grad {
        let has_purple_tone = contains_ci(hay, b"purple")
            || contains_ci(hay, b"violet")
            || contains_ci(hay, b"indigo")
            || contains_ci(hay, b"fuchsia")
            || contains_ci(hay, b"magenta")
            || contains_ci(hay, b"#7c3aed")
            || contains_ci(hay, b"#8b5cf6")
            || contains_ci(hay, b"#6366f1")
            || contains_ci(hay, b"#a855f7")
            || contains_ci(hay, b"#9333ea")
            || contains_ci(hay, b"#4f46e5")
            || contains_ci(hay, b"#6d28d9");
        if has_purple_tone {
            return true;
        }
    }
    contains_ci(hay, b"from-purple")
        || contains_ci(hay, b"from-violet")
        || contains_ci(hay, b"from-indigo")
        || contains_ci(hay, b"to-purple")
        || contains_ci(hay, b"to-violet")
        || contains_ci(hay, b"to-indigo")
}

/// Checks for AI cliché buzzwords.
fn has_ai_buzzwords(hay: &[u8]) -> bool {
    contains_word_ci(hay, b"delve")
        || contains_word_ci(hay, b"tapestry")
        || contains_word_ci(hay, b"seamless")
        || contains_word_ci(hay, b"seamlessly")
        || contains_word_ci(hay, b"elevate")
        || contains_word_ci(hay, b"leverage")
        || contains_word_ci(hay, b"supercharge")
        || contains_word_ci(hay, b"revolutionize")
        || contains_word_ci(hay, b"unleash")
        || contains_ci(hay, b"game-changer")
        || contains_ci(hay, b"cutting-edge")
        || contains_ci(hay, b"ai-powered")
        || contains_ci(hay, b"it's not just")
}

/// Checks for UTF-8 em dash (U+2014: E2 80 94) or HTML &mdash;.
fn has_em_dash(hay: &[u8]) -> bool {
    if contains_ci(hay, b"&mdash;") || contains_ci(hay, b"&#8212;") {
        return true;
    }
    if hay.len() >= 3 {
        for i in 0..=hay.len() - 3 {
            if hay[i] == 0xE2 && hay[i + 1] == 0x80 && hay[i + 2] == 0x94 {
                return true;
            }
        }
    }
    false
}

/// Checks for Lucide icons or clichéd AI sparkle/brain/wand icons.
fn has_lucide_or_slop_icons(hay: &[u8]) -> bool {
    contains_ci(hay, b"lucide-react")
        || contains_ci(hay, b"lucide-icons")
        || contains_word_ci(hay, b"lucide")
        || contains_word_ci(hay, b"sparkles")
        || contains_ci(hay, b"braincircuit")
        || contains_ci(hay, b"wand2")
}

/// Checks for pulsing status dots / neon glows.
fn has_pulse_neon(hay: &[u8]) -> bool {
    contains_ci(hay, b"animate-pulse")
        || contains_ci(hay, b"animate-ping")
        || contains_ci(hay, b"neon-glow")
        || contains_ci(hay, b"glow-purple")
}

/// Checks for vague placeholder CTAs or Lorem Ipsum.
fn has_generic_copy(hay: &[u8]) -> bool {
    contains_ci(hay, b"get started") || contains_ci(hay, b"lorem ipsum")
}

/// Checks for bluish-grey dark canvas tints forbidden by Vouy neutral surface rules.
fn has_slate_dark_tint(hay: &[u8]) -> bool {
    contains_ci(hay, b"#0f172a")
        || contains_ci(hay, b"#111827")
        || contains_ci(hay, b"#1e293b")
        || contains_ci(hay, b"#1f2937")
        || contains_ci(hay, b"bg-slate-900")
        || contains_ci(hay, b"bg-slate-950")
        || contains_ci(hay, b"bg-gray-900")
}

fn evaluate_slop(data: &[u8]) -> (u32, u32) {
    if data.is_empty() {
        return (100, 0);
    }

    let mut mask: u32 = 0;
    let mut penalty: u32 = 0;

    if has_banned_font(data) {
        mask |= FLAG_BANNED_FONT;
        penalty += 15;
    }
    if has_box_shadow(data) {
        mask |= FLAG_BOX_SHADOW;
        penalty += 12;
    }
    if has_backdrop_blur(data) {
        mask |= FLAG_BACKDROP_BLUR;
        penalty += 10;
    }
    if has_purple_gradient(data) {
        mask |= FLAG_PURPLE_GRADIENT;
        penalty += 14;
    }
    if has_ai_buzzwords(data) {
        mask |= FLAG_AI_BUZZWORDS;
        penalty += 12;
    }
    if has_em_dash(data) {
        mask |= FLAG_EM_DASH;
        penalty += 8;
    }
    if has_lucide_or_slop_icons(data) {
        mask |= FLAG_LUCIDE_ICONS;
        penalty += 12;
    }
    if has_pulse_neon(data) {
        mask |= FLAG_PULSE_NEON;
        penalty += 8;
    }
    if has_generic_copy(data) {
        mask |= FLAG_GENERIC_COPY;
        penalty += 6;
    }
    if has_slate_dark_tint(data) {
        mask |= FLAG_SLATE_DARK_TINT;
        penalty += 6;
    }

    let score = 100u32.saturating_sub(penalty);
    (score, mask)
}

/// Returns packed u32: low 8 bits = deterministic anti-slop score (0..=100),
/// upper 24 bits = issue bitmask (`packed >> 8`).
#[no_mangle]
pub extern "C" fn slop_score(ptr: *const u8, len: usize) -> u32 {
    if ptr.is_null() || len == 0 {
        return 100;
    }
    let data = unsafe { slice::from_raw_parts(ptr, len) };
    let (score, mask) = evaluate_slop(data);
    (mask << 8) | (score & 0xFF)
}

/// Estimates total token cost in micro-USD (1 USD = 1,000,000 micro-USD).
/// `rate_in` and `rate_out` are USD per 1,000,000 tokens (e.g. 3.0 and 15.0).
#[no_mangle]
pub extern "C" fn estimate_cost_micro_usd(
    input_tokens: u32,
    output_tokens: u32,
    rate_in: f64,
    rate_out: f64,
) -> u32 {
    let r_in = if rate_in.is_finite() && rate_in > 0.0 { rate_in } else { 0.0 };
    let r_out = if rate_out.is_finite() && rate_out > 0.0 { rate_out } else { 0.0 };
    let total = (input_tokens as f64) * r_in + (output_tokens as f64) * r_out;
    if !total.is_finite() || total <= 0.0 {
        return 0;
    }
    if total >= u32::MAX as f64 {
        return u32::MAX;
    }
    total.round() as u32
}

/// Counts whitespace-delimited words in UTF-8 bytes.
#[no_mangle]
pub extern "C" fn count_words(ptr: *const u8, len: usize) -> u32 {
    if ptr.is_null() || len == 0 {
        return 0;
    }
    let data = unsafe { slice::from_raw_parts(ptr, len) };
    let mut words: u32 = 0;
    let mut in_word = false;
    for &b in data {
        let is_space = matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c);
        if is_space {
            in_word = false;
        } else if !in_word {
            in_word = true;
            words += 1;
        }
    }
    words
}
