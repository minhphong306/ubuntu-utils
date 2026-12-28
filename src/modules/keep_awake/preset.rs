use std::time::{Duration, Instant};

/// Keep-awake mode selected by the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KeepAwake {
    /// Suspend/idle inhibition released.
    #[default]
    Off,
    /// Inhibit for a fixed number of minutes.
    ForMinutes(u64),
    /// Inhibit until manually turned off.
    Indefinite,
}

impl KeepAwake {
    /// All presets offered by the tray menu and the window controls.
    pub const PRESETS: [Self; 5] = [
        Self::ForMinutes(15),
        Self::ForMinutes(30),
        Self::ForMinutes(60),
        Self::Indefinite,
        Self::Off,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::ForMinutes(15) => "15 minutes",
            Self::ForMinutes(30) => "30 minutes",
            Self::ForMinutes(60) => "1 hour",
            Self::Indefinite => "Indefinite",
            Self::Off => "Off",
            Self::ForMinutes(_) => "Custom",
        }
    }

    /// The deadline for a timed preset started at `from`.
    pub fn deadline(self, from: Instant) -> Option<Instant> {
        match self {
            Self::ForMinutes(mins) => Some(from + Duration::from_secs(mins * 60)),
            Self::Indefinite | Self::Off => None,
        }
    }
}

/// Human-readable remaining time for an active keep-awake session.
pub fn describe(mode: KeepAwake, deadline: Option<Instant>, now: Instant) -> String {
    match (mode, deadline) {
        (KeepAwake::Off, _) => "Off".to_string(),
        (KeepAwake::Indefinite, _) => "Indefinite".to_string(),
        (KeepAwake::ForMinutes(_), Some(deadline)) => {
            let left = deadline.saturating_duration_since(now);
            format!("{} left", format_duration(left))
        }
        (KeepAwake::ForMinutes(_), None) => "On".to_string(),
    }
}

/// Format a duration as e.g. `1h 05m`, `12m` or `45s`.
pub fn format_duration(d: Duration) -> String {
    let secs = d.as_secs();
    let (h, m, s) = (secs / 3600, (secs % 3600) / 60, secs % 60);
    if h > 0 {
        format!("{h}h {m:02}m")
    } else if m > 0 {
        format!("{m}m {s:02}s")
    } else {
        format!("{s}s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_labels() {
        assert_eq!(KeepAwake::ForMinutes(15).label(), "15 minutes");
        assert_eq!(KeepAwake::ForMinutes(60).label(), "1 hour");
        assert_eq!(KeepAwake::Indefinite.label(), "Indefinite");
        assert_eq!(KeepAwake::Off.label(), "Off");
    }

    #[test]
    fn timed_presets_have_deadlines() {
        let now = Instant::now();
        assert_eq!(
            KeepAwake::ForMinutes(15).deadline(now),
            Some(now + Duration::from_secs(900))
        );
        assert_eq!(KeepAwake::Indefinite.deadline(now), None);
        assert_eq!(KeepAwake::Off.deadline(now), None);
    }

    #[test]
    fn describe_modes() {
        let now = Instant::now();
        assert_eq!(describe(KeepAwake::Off, None, now), "Off");
        assert_eq!(describe(KeepAwake::Indefinite, None, now), "Indefinite");
        let deadline = now + Duration::from_secs(15 * 60);
        assert_eq!(
            describe(KeepAwake::ForMinutes(15), Some(deadline), now),
            "15m 00s left"
        );
    }

    #[test]
    fn describe_expired_is_zero() {
        let now = Instant::now();
        let past = now - Duration::from_secs(5);
        assert_eq!(
            describe(KeepAwake::ForMinutes(15), Some(past), now),
            "0s left"
        );
    }

    #[test]
    fn format_duration_units() {
        assert_eq!(format_duration(Duration::from_secs(45)), "45s");
        assert_eq!(format_duration(Duration::from_secs(65)), "1m 05s");
        assert_eq!(format_duration(Duration::from_secs(3700)), "1h 01m");
    }
}
