//! Minimal `key=value` config parsing (blank lines and `#` comments
//! ignored, keys/values trimmed) plus URL form decoding for tiny
//! hand-rolled HTTP servers.

pub fn parse_kv(text: &str) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            pairs.push((key.trim().to_string(), value.trim().to_string()));
        }
    }
    pairs
}

pub fn get<'a>(pairs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    pairs
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

pub fn url_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                match u8::from_str_radix(hex, 16) {
                    Ok(b) => {
                        out.push(b);
                        i += 3;
                    }
                    Err(_) => {
                        out.push(bytes[i]);
                        i += 1;
                    }
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

pub fn parse_form(body: &str) -> Vec<(String, String)> {
    body.split('&')
        .filter(|p| !p.is_empty())
        .map(|pair| {
            let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
            (url_decode(k), url_decode(v))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kv_parsing_and_lookup() {
        let pairs =
            parse_kv("# comment\n\ndevice_name = Bob's Phone \nwatch_quiet_secs=30\nother=x\n");
        assert_eq!(get(&pairs, "device_name"), Some("Bob's Phone"));
        assert_eq!(get(&pairs, "watch_quiet_secs"), Some("30"));
        assert_eq!(get(&pairs, "missing"), None);
    }

    #[test]
    fn form_decoding() {
        assert_eq!(url_decode("a+b%26c%20d"), "a b&c d");
        assert_eq!(
            parse_form("device_name=A+B&watch_quiet_secs=45"),
            vec![
                ("device_name".to_string(), "A B".to_string()),
                ("watch_quiet_secs".to_string(), "45".to_string()),
            ]
        );
    }
}
