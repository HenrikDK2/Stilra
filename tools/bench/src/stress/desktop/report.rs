use super::{BTreeMap, BTreeSet, Instant, Result, Write, fs};
const ROLES: &[&str] = &[
    "panel",
    "wallpaper",
    "files",
    "stilra-task-manager",
    "image-viewer",
    "stilra-seek",
    "screenshot",
    "osd-power",
    "osd",
    "osd-microphone",
    "notifications",
    "stilra-ssh-askpass",
    "Files open",
    "Files save",
    "stilra-polkit",
    "stilra-network-secret",
    "stilra-keyring-prompt",
    "Portal access",
    "Portal color picker",
    "Shortcut editor",
    "lock",
    "stilra-greeter",
];

pub(super) struct Evidence {
    pub(super) errors: Vec<String>,
    pub(super) bindings: BTreeMap<String, &'static str>,
    pub(super) done: BTreeSet<String>,
    pub(super) apps: BTreeSet<String>,
    pub(super) output: fs::File,
}

impl Evidence {
    // Preserve independent results after a failed group. Every failure still fails the run.
    pub(super) fn record(&mut self, result: Result<()>) -> Result<()> {
        if let Err(error) = result {
            self.line(&format!("| failed | | {error} | |"))?;
            self.errors.push(error);
        }
        Ok(())
    }

    pub(super) fn line(&mut self, text: &str) -> Result<()> {
        println!("{text}");
        writeln!(self.output, "{text}").map_err(|e| e.to_string())
    }

    pub(super) fn observed(&mut self, key: &str, what: &str, start: Instant) -> Result<()> {
        let action = self
            .bindings
            .get(key)
            .ok_or_else(|| format!("unregistered key {key}"))?;
        self.done.insert(key.into());
        self.line(&format!(
            "| {key} | {action} | {what} | {:.1} |",
            start.elapsed().as_secs_f64() * 1000.
        ))
    }

    pub(super) fn app(&mut self, name: &str, start: Instant, id: i64, frame: i64) -> Result<()> {
        self.apps.insert(name.into());
        self.line(&format!(
            "| app | {name} | mapped surface {id}, frame {frame} | {:.1} |",
            start.elapsed().as_secs_f64() * 1000.
        ))
    }

    pub(super) fn missing(&self) -> Vec<String> {
        self.bindings
            .keys()
            .filter(|key| !self.done.contains(*key))
            .cloned()
            .chain(
                ROLES
                    .iter()
                    .filter(|name| !self.apps.contains(**name))
                    .map(|name| name.to_string()),
            )
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Scratch, scene};
    use super::*;

    #[test]
    fn interactive_stress_builds_the_shipped_desktop() {
        // A package added to the desktop must get a stress fixture, even without a .desktop entry.
        let root = crate::common::repo::root();
        let nix = std::fs::read_to_string(root.join("nix/packages.nix")).unwrap();
        let justfile = std::fs::read_to_string(root.join(".justfile")).unwrap();
        let recipe = justfile
            .split_once("build_stress() {")
            .unwrap()
            .1
            .split_once("\n    }")
            .unwrap()
            .0;
        let components = nix
            .split_once("components = { inherit ")
            .unwrap()
            .1
            .split_once(';')
            .unwrap()
            .0;
        let optional = nix
            .split_once("paths = builtins.attrValues components ++ pkgs.lib.optional enableSeek ")
            .unwrap()
            .1
            .split_once(';')
            .unwrap()
            .0;
        // The helper's destination contains a placeholder. Check each concrete
        // call as well as any entries installed directly.
        let calls = nix.split("desktopEntry ").skip(1).filter_map(|args| {
            let args = args.trim_start();
            if args.starts_with('=') {
                return None;
            }
            let name = args
                .split('"')
                .nth(3)
                .expect("desktopEntry directory and name");
            Some(name)
        });
        let launchers: Vec<_> = nix
            .split("$out/share/applications/")
            .skip(1)
            .map(|entry| entry.split_once(".desktop").expect("desktop entry").0)
            .filter(|name| *name != "${name}")
            .chain(calls)
            .collect();
        assert!(!launchers.is_empty(), "installed launcher registry moved");
        for name in launchers {
            assert!(
                ROLES.contains(&name),
                "missing installed application {name}"
            );
        }
        for component in components.split_whitespace().chain([optional]) {
            let role = match component {
                "greeter" => "stilra-greeter",
                "polkit" => "stilra-polkit",
                "wm" => "Portal color picker",
                "stilra-profile" => {
                    let keys = scene::desktop_keys();
                    assert_eq!(keys.get("Super+Shift+F12"), Some(&"profile toggle"));
                    continue;
                }
                name => name,
            };
            assert!(
                ROLES.contains(&role),
                "missing required desktop role {role}"
            );
            let package = match component {
                "greeter" => "stilra-greeter",
                "polkit" => "stilra-polkit",
                "notifications" => "stilra-notifications-daemon",
                name => name,
            };
            assert!(
                recipe.split_whitespace().any(|token| {
                    let token = token.trim_end_matches(')');
                    token == package || token.strip_prefix("stilra-") == Some(package)
                }),
                "missing stress build for {package}"
            );
        }
    }

    #[test]
    fn coverage_requires_both_aliases_and_independent_maps() {
        let dir = Scratch::new("desktop-report").unwrap();
        let mut report = Evidence {
            bindings: scene::desktop_keys(),
            errors: Vec::new(),
            done: BTreeSet::new(),
            apps: BTreeSet::new(),
            output: fs::File::create(dir.path().join("report")).unwrap(),
        };
        let started = Instant::now();
        report.observed("Super+D", "closed", started).unwrap();
        report.observed("Super+E", "files", started).unwrap();
        let missing = report.missing();
        assert!(missing.iter().any(|key| key == "files"));
        assert!(missing.iter().any(|key| key == "Alt+F4"));
        assert!(missing.iter().all(|key| key != "Super+D"));
        assert!(report.observed("unknown", "injected", started).is_err());
        report.app("files", started, 1, 2).unwrap();
        assert!(report.missing().iter().all(|key| key != "files"));
        report.record(Err("late".into())).unwrap();
        assert_eq!(report.errors, ["late"]);
    }
}
