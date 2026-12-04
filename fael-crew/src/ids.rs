//! ids and clocks (vendored from fael-core for crate-cut): ULID + RFC 3339.

use std::time::{SystemTime, UNIX_EPOCH};

const CROCKFORD: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

pub fn ulid() -> String {
    ulid_at(now_ms())
}

pub fn ulid_at(ms: u64) -> String {
    let mut rnd = [0u8; 16];
    getrandom::fill(&mut rnd[6..]).expect("OS random source");
    let n = ((ms as u128 & 0xFFFF_FFFF_FFFF) << 80) | u128::from_be_bytes(rnd);
    (0..26)
        .rev()
        .map(|i| CROCKFORD[((n >> (5 * i)) & 31) as usize] as char)
        .collect()
}

fn crockford_val(c: char) -> Option<u8> {
    match c {
        '0'..='9' => Some(c as u8 - b'0'),
        'A'..='H' => Some(c as u8 - b'A' + 10),
        'J'..='K' => Some(c as u8 - b'J' + 18),
        'M' => Some(20),
        'N' => Some(21),
        'P'..='T' => Some(c as u8 - b'P' + 22),
        'V'..='Z' => Some(c as u8 - b'V' + 27),
        'a'..='h' => Some(c as u8 - b'a' + 10),
        'j'..='k' => Some(c as u8 - b'j' + 18),
        'm' => Some(20),
        'n' => Some(21),
        'p'..='t' => Some(c as u8 - b'p' + 22),
        'v'..='z' => Some(c as u8 - b'v' + 27),
        _ => None,
    }
}

pub fn looks_like_id(tok: &str) -> bool {
    (8..=26).contains(&tok.len())
        && tok.as_bytes().first() == Some(&b'0')
        && tok.chars().all(|c| crockford_val(c).is_some())
        && !tok.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub fn rfc3339(ms: u64) -> String {
    let secs = ms / 1000;
    let (days, sod) = (secs / 86_400, secs % 86_400);
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z",
        sod / 3600,
        sod / 60 % 60,
        sod % 60,
        ms % 1000,
    )
}

pub fn ts_ms(s: &str) -> Option<i64> {
    let (dt, off) = match s.strip_suffix('Z').or_else(|| s.strip_suffix('z')) {
        Some(d) => (d, 0i64),
        None => {
            let i = s.rfind(['+', '-'])?;
            if i == 0 || s.as_bytes().get(i - 1) == Some(&b'T') {
                return None;
            }
            let (d, z) = s.split_at(i);
            let (h, m) = z[1..].split_once(':')?;
            let secs: i64 = h.parse::<i64>().ok()? * 3600 + m.parse::<i64>().ok()? * 60;
            (d, if z.starts_with('-') { -secs } else { secs })
        }
    };
    let (d, t) = dt.split_once('T')?;
    let mut d = d.split('-');
    let (y, mo, day): (i64, i64, i64) = (
        d.next()?.parse().ok()?,
        d.next()?.parse().ok()?,
        d.next()?.parse().ok()?,
    );
    let mut t = t.split(':');
    let (h, mi): (i64, i64) = (t.next()?.parse().ok()?, t.next()?.parse().ok()?);
    let ssec = t.next()?;
    let (sec_s, frac_s) = match ssec.split_once('.') {
        Some((a, b)) => (a, Some(b)),
        None => (ssec, None),
    };
    let sec: i64 = sec_s.parse().ok()?;
    let frac_ms: i64 = frac_s
        .map(|f| {
            let digits: String = f.chars().take_while(|c| c.is_ascii_digit()).collect();
            format!("{:0<3}", &digits[..digits.len().min(3)])
                .parse()
                .unwrap_or(0)
        })
        .unwrap_or(0);
    if !(1..=12).contains(&mo) || !(1..=31).contains(&day) || h > 23 || mi > 59 || sec > 60 {
        return None;
    }
    Some(
        days_from_civil(y, mo, day) * 86_400_000
            + (h * 3600 + mi * 60 + sec - off) * 1000
            + frac_ms,
    )
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = (m + 9).rem_euclid(12);
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}
