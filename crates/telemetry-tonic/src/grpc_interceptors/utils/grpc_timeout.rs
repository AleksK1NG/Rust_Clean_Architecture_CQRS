//! Discussion of the title `grpc-timeout`.

use std::time::Duration;

/// `grpc-timeout`: up to 8 digits and `H|M|S|m|u|n` unit; incorrect value is `None`.
pub(in crate::grpc_interceptors) fn parse_grpc_timeout(timeout_header: &str) -> Option<Duration> {
    let timeout_unit = timeout_header.chars().last()?;
    let timeout_digits = &timeout_header[..timeout_header.len() - timeout_unit.len_utf8()];

    // Require one to eight ASCII digits before the timeout unit.
    if timeout_digits.is_empty() || timeout_digits.len() > 8 || !timeout_digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }

    let timeout_amount: u64 = timeout_digits.parse().ok()?;
    match timeout_unit {
        'H' => Some(Duration::from_secs(timeout_amount * 3600)),
        'M' => Some(Duration::from_secs(timeout_amount * 60)),
        'S' => Some(Duration::from_secs(timeout_amount)),
        'm' => Some(Duration::from_millis(timeout_amount)),
        'u' => Some(Duration::from_micros(timeout_amount)),
        'n' => Some(Duration::from_nanos(timeout_amount)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::parse_grpc_timeout;

    #[test]
    fn parses_all_timeout_units_and_rejects_invalid_metadata() {
        for (timeout_input, expected_timeout) in [
            ("1H", Duration::from_secs(3600)),
            ("2M", Duration::from_secs(120)),
            ("3S", Duration::from_secs(3)),
            ("00000004m", Duration::from_millis(4)),
            ("5u", Duration::from_micros(5)),
            ("6n", Duration::from_nanos(6)),
            ("0m", Duration::ZERO),
        ] {
            assert_eq!(parse_grpc_timeout(timeout_input), Some(expected_timeout), "{timeout_input}");
        }

        for timeout_input in ["", "S", " 2S", "-2S", "000000001S", "1.5S", "1s", "1ж"] {
            assert_eq!(parse_grpc_timeout(timeout_input), None, "{timeout_input}");
        }
    }
}
