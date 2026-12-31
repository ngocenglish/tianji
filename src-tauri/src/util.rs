use once_cell::sync::Lazy;
use std::time::Duration;

static HTTP_CLIENT: Lazy<reqwest::Client> = Lazy::new(|| {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .pool_idle_timeout(Duration::from_secs(90))
        .timeout(Duration::from_secs(60))
        .build()
        .expect("Failed to construct shared reqwest::Client")
});

/// Shared connection-pooled HTTP client. Callers may override `.timeout(...)` per request.
pub fn http_client() -> &'static reqwest::Client {
    &HTTP_CLIENT
}

/// UTF-8 safe character-count truncation (never panics on Vietnamese/CJK multi-byte boundaries).
pub fn truncate_chars(s: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    match s.char_indices().nth(max_chars) {
        Some((byte_idx, _)) => s[..byte_idx].to_string(),
        None => s.to_string(),
    }
}

/// UTF-8 safe truncation appending `\n...[truncated]` when content exceeds `max_chars`.
pub fn truncate_chars_with_ellipsis(s: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    match s.char_indices().nth(max_chars) {
        Some((byte_idx, _)) => {
            let mut out = String::with_capacity(byte_idx + 16);
            out.push_str(&s[..byte_idx]);
            out.push_str("\n...[truncated]");
            out
        }
        None => s.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_truncate_chars_multibyte_boundaries() {
        let vn_zh = "Thiên Cơ 天机 — Xin chào chủ nhân! 谨遵主命。";
        let total = vn_zh.chars().count();
        for limit in 0..=total + 3 {
            let t = truncate_chars(vn_zh, limit);
            assert_eq!(t.chars().count(), limit.min(total));
            let te = truncate_chars_with_ellipsis(vn_zh, limit);
            if limit > 0 && limit < total {
                assert!(te.ends_with("\n...[truncated]"));
            }
        }
    }
}
