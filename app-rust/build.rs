// Embed the application icon into the Windows .exe (no-op for other targets).
// The icon ships in the repo as base64 text (icon.ico.b64) so the source
// tree stays text-only; decode it to a real .ico here before compiling app.rc.
// NOTE: build.rs runs on the host, so check the TARGET os via env, not cfg!.
fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let b64 = std::fs::read_to_string("icon.ico.b64").unwrap_or_default();
        if let Some(bytes) = decode_base64(&b64) {
            let _ = std::fs::write("icon.ico", bytes);
        }
        embed_resource::compile("app.rc", embed_resource::NONE);
    }
}

fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let mut table = [255u8; 256];
    let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    for (i, c) in alphabet.iter().enumerate() {
        table[*c as usize] = i as u8;
    }
    let mut out = Vec::new();
    let mut acc: u32 = 0;
    let mut nbits = 0;
    for ch in input.bytes() {
        if ch == b'=' || ch.is_ascii_whitespace() {
            continue;
        }
        let v = table[ch as usize];
        if v == 255 {
            return None;
        }
        acc = (acc << 6) | v as u32;
        nbits += 6;
        if nbits >= 8 {
            nbits -= 8;
            out.push((acc >> nbits) as u8);
        }
    }
    Some(out)
}
