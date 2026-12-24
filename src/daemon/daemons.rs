//! ZoneMinder daemon definitions.

/// Definition of a ZoneMinder daemon.
#[derive(Debug, Clone)]
pub struct DaemonDefinition {
    /// Unique name for the daemon
    pub name: &'static str,
    /// Command to execute
    pub command: &'static str,
    /// Default arguments passed on first spawn. Required for Perl helpers
    /// that exit immediately unless told to run as a long-lived daemon
    /// (e.g. `zmfilter.pl --daemon`, `zmaudit.pl --continuous`).
    pub default_args: &'static [&'static str],
    /// Description of what the daemon does
    pub description: &'static str,
    /// Whether this daemon should auto-restart on failure
    pub auto_restart: bool,
    /// Whether only one instance of this daemon is allowed
    pub singleton: bool,
    /// Whether this daemon requires database access
    pub requires_db: bool,
    /// Startup priority (lower = earlier)
    pub priority: u8,
}

/// All ZoneMinder daemons managed by zmdc.
pub const ZM_DAEMONS: &[DaemonDefinition] = &[
    DaemonDefinition {
        name: "zmfilter",
        command: "zmfilter.pl",
        // Without --daemon, zmfilter.pl runs filters once and exits, causing the
        // supervisor to respawn it in a tight loop.
        default_args: &["--daemon"],
        description: "Event filter daemon - handles event filtering and deletion",
        auto_restart: true,
        singleton: true,
        requires_db: true,
        priority: 10,
    },
    DaemonDefinition {
        name: "zmaudit",
        command: "zmaudit.pl",
        // Without --continuous, zmaudit.pl runs a single audit pass and exits.
        default_args: &["--continuous"],
        description: "Audit daemon - verifies event filesystem consistency",
        auto_restart: true,
        singleton: true,
        requires_db: true,
        priority: 20,
    },
    DaemonDefinition {
        name: "zmtrigger",
        command: "zmtrigger.pl",
        default_args: &[],
        description: "Trigger daemon - handles external alarm triggers",
        auto_restart: true,
        singleton: true,
        requires_db: true,
        priority: 30,
    },
    DaemonDefinition {
        name: "zmcontrol",
        command: "zmcontrol.pl",
        default_args: &[],
        description: "PTZ control daemon - handles camera pan/tilt/zoom",
        auto_restart: true,
        singleton: false, // One per controllable monitor
        requires_db: true,
        priority: 40,
    },
    DaemonDefinition {
        name: "zmtrack",
        command: "zmtrack.pl",
        default_args: &[],
        description: "Tracking daemon - handles motion tracking",
        auto_restart: true,
        singleton: false, // One per tracking monitor
        requires_db: true,
        priority: 50,
    },
    // NOTE: zmwatch.pl is no longer needed - its functionality (monitoring capture
    // daemons and restarting them) is now integrated into the Rust DaemonManager's
    // health check loop.
    DaemonDefinition {
        name: "zmstats",
        command: "zmstats.pl",
        default_args: &[],
        description: "Stats daemon - collects system statistics",
        auto_restart: true,
        singleton: true,
        requires_db: true,
        priority: 70,
    },
    DaemonDefinition {
        name: "zmtelemetry",
        command: "zmtelemetry.pl",
        default_args: &[],
        description: "Telemetry daemon - sends anonymous usage stats",
        auto_restart: true,
        singleton: true,
        requires_db: true,
        priority: 80,
    },
    DaemonDefinition {
        name: "zmeventnotification",
        command: "zmeventnotification.pl",
        default_args: &[],
        description: "Event notification daemon - sends push notifications",
        auto_restart: true,
        singleton: true,
        requires_db: true,
        priority: 90,
    },
    DaemonDefinition {
        name: "zm_rtsp_server",
        command: "zm_rtsp_server",
        default_args: &[],
        description: "RTSP restream server - re-serves monitors over RTSP",
        auto_restart: true,
        singleton: true,
        requires_db: true,
        priority: 75,
    },
    DaemonDefinition {
        name: "zmneolink",
        command: "zmneolink.pl",
        default_args: &[],
        description: "Neolink daemon - serves Baichuan-only Reolink cameras as RTSP",
        auto_restart: true,
        singleton: true,
        requires_db: true,
        priority: 76,
    },
    DaemonDefinition {
        name: "zmc",
        command: "zmc",
        default_args: &[],
        description: "Capture daemon - captures video from cameras",
        auto_restart: true,
        singleton: false, // One per monitor (or device)
        requires_db: false,
        priority: 5, // Start early
    },
    DaemonDefinition {
        name: "zma",
        command: "zma",
        default_args: &[],
        // Analysis has run inside zmc since 1.36; `zma -e <event>` re-analyses
        // one recorded event and exits, so it is never restarted (#160).
        description: "Event re-analysis - re-runs motion detection on a recorded event",
        auto_restart: false,
        singleton: false,
        requires_db: true,
        priority: 6,
    },
];

impl DaemonDefinition {
    /// Find a daemon definition by name.
    pub fn find_by_name(name: &str) -> Option<&'static DaemonDefinition> {
        ZM_DAEMONS.iter().find(|d| d.name == name)
    }

    /// Find a daemon definition by command.
    pub fn find_by_command(command: &str) -> Option<&'static DaemonDefinition> {
        ZM_DAEMONS.iter().find(|d| d.command == command)
    }

    /// Every command the supervisor can spawn, for the orphan sweep.
    pub fn commands() -> impl Iterator<Item = &'static str> {
        ZM_DAEMONS.iter().map(|d| d.command)
    }

    /// Get all singleton daemons (for system startup).
    pub fn singletons() -> impl Iterator<Item = &'static DaemonDefinition> {
        ZM_DAEMONS.iter().filter(|d| d.singleton)
    }

    /// Get daemons sorted by startup priority.
    pub fn by_priority() -> Vec<&'static DaemonDefinition> {
        let mut daemons: Vec<_> = ZM_DAEMONS.iter().collect();
        daemons.sort_by_key(|d| d.priority);
        daemons
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_find_by_name() {
        let daemon = DaemonDefinition::find_by_name("zmfilter");
        assert!(daemon.is_some());
        assert_eq!(daemon.unwrap().command, "zmfilter.pl");
    }

    #[test]
    fn test_find_by_command() {
        let daemon = DaemonDefinition::find_by_command("zmc");
        assert!(daemon.is_some());
        assert_eq!(daemon.unwrap().name, "zmc");
    }

    #[test]
    fn test_find_nonexistent() {
        assert!(DaemonDefinition::find_by_name("nonexistent").is_none());
        assert!(DaemonDefinition::find_by_command("nonexistent").is_none());
    }

    #[test]
    fn zm_rtsp_server_is_a_known_singleton() {
        // Regression (#161): zmdc rejected `start zm_rtsp_server` as an
        // invalid daemon spec.
        let d = DaemonDefinition::find_by_command("zm_rtsp_server").expect("known");
        assert!(d.singleton && d.requires_db);
    }

    #[test]
    fn zma_is_a_one_shot_job_not_a_supervised_daemon() {
        // Regression (#160): zma per monitor exits at once on ZoneMinder
        // master and was restarted forever.
        let d = DaemonDefinition::find_by_command("zma").expect("known");
        assert!(!d.auto_restart);
    }

    #[test]
    fn test_singletons() {
        let singletons: Vec<_> = DaemonDefinition::singletons().collect();
        // zmfilter, zmaudit, zmtrigger, zmstats, zmtelemetry, zmeventnotification
        // NOTE: zmwatch.pl removed - functionality now in Rust DaemonManager
        assert!(singletons.iter().all(|d| d.singleton));
        assert!(singletons.iter().any(|d| d.name == "zmfilter"));
        assert!(singletons.iter().any(|d| d.name == "zmstats"));
    }

    /// zmfilter.pl and zmaudit.pl exit immediately unless invoked with their
    /// daemon-mode flags, which causes the supervisor to respawn them in a
    /// tight loop. Lock the flags in so the regression can't sneak back.
    #[test]
    fn test_perl_singletons_have_daemon_flags() {
        let zmfilter = DaemonDefinition::find_by_name("zmfilter").unwrap();
        assert_eq!(zmfilter.default_args, &["--daemon"]);

        let zmaudit = DaemonDefinition::find_by_name("zmaudit").unwrap();
        assert_eq!(zmaudit.default_args, &["--continuous"]);
    }

    #[test]
    fn test_by_priority() {
        let ordered = DaemonDefinition::by_priority();
        // zmc should come first (priority 5)
        assert_eq!(ordered[0].name, "zmc");
        // Then zma (priority 6)
        assert_eq!(ordered[1].name, "zma");
    }

    #[test]
    fn test_all_daemons_have_unique_names() {
        let mut names: Vec<_> = ZM_DAEMONS.iter().map(|d| d.name).collect();
        let len_before = names.len();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), len_before, "Daemon names must be unique");
    }
}
