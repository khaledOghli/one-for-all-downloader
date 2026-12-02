//! "1-10, 15, 20-, -3": which of a list are wanted.

use crate::{Error, Result};

/// Positions counted from 0, in the order of the list. `-3` means the last three.
pub fn pick(text: &str, count: usize) -> Result<Vec<usize>> {
    let bad = || Error::invalid("Write which ones you want like this: 1-10, 15, 20-");
    let mut on = vec![false; count];
    for part in text.split([',', ';', ' ']).filter(|p| !p.is_empty()) {
        let number = |s: &str| s.parse::<usize>().ok().filter(|n| *n > 0 && s.len() <= 7).ok_or_else(bad);
        let (a, b) = match part.split_once('-') {
            None => (number(part)?, number(part)?),
            Some(("", last)) => (count.saturating_sub(number(last)?) + 1, count),
            Some((from, "")) => (number(from)?, count),
            Some((from, to)) => (number(from)?, number(to)?),
        };
        if a > b && b != count {
            return Err(bad());
        }
        for x in on.iter_mut().take(b).skip(a - 1) {
            *x = true;
        }
    }
    Ok(on.iter().enumerate().filter(|(_, x)| **x).map(|(i, _)| i).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges() {
        let p = |t: &str| pick(t, 10).ok();
        assert_eq!(p("1-3, 5"), Some(vec![0, 1, 2, 4]));
        assert_eq!(p("8-"), Some(vec![7, 8, 9]));
        assert_eq!(p("-2"), Some(vec![8, 9]));
        assert_eq!(p("9-99"), Some(vec![8, 9]));
        assert_eq!(p("-50"), Some((0..10).collect()));
        assert_eq!(p("3,3,1"), Some(vec![0, 2]));
        assert_eq!(p(""), Some(vec![]));
        assert_eq!(p("20-"), Some(vec![]));
        for bad in ["a", "0", "3-1", "1-2-3", "--1", "99999999999", "1-x", "-0"] {
            assert_eq!(p(bad), None, "{bad}");
        }
    }
}
