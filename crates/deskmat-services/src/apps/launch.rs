//! Starts applications on their own, apart from the shell.

use std::env;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use anyhow::{Context, Result};

use super::DesktopApp;

/// Terminals to run a `Terminal=true` application in, with what goes before
/// its command line.
const TERMINALS: [(&str, &[&str]); 8] = [
    ("xdg-terminal-exec", &[]),
    ("ghostty", &["-e"]),
    ("kitty", &[]),
    ("foot", &[]),
    ("alacritty", &["-e"]),
    ("wezterm", &["start", "--"]),
    ("konsole", &["-e"]),
    ("xterm", &["-e"]),
];

impl DesktopApp {
    /// Launch the application.
    pub fn launch(&self) -> Result<()> {
        let mut words = command_line(&self.exec, &self.name);
        if self.terminal {
            let mut terminal = terminal().context("No terminal to run it in was found")?;
            terminal.append(&mut words);
            words = terminal;
        }
        let (program, arguments) = words.split_first().context("The entry has no command")?;

        let mut command = Command::new(program);
        command
            .args(arguments)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            // Signals to the shell's group must not reach it.
            .process_group(0);
        if let Some(dir) = self.working_dir.as_ref().filter(|dir| dir.is_dir()) {
            command.current_dir(dir);
        }
        let mut child = command
            .spawn()
            .with_context(|| format!("Failed to start {program}"))?;
        // Someone has to wait for it, or it stays a zombie after it ends.
        std::thread::spawn(move || child.wait());
        Ok(())
    }
}

fn terminal() -> Option<Vec<String>> {
    let chosen = env::var("TERMINAL").ok().filter(|name| !name.is_empty());
    if let Some(name) = &chosen {
        let known = TERMINALS.iter().find(|(known, _)| known == name);
        let before = known.map_or(&["-e"][..], |(_, before)| before);
        if in_path(name).is_some() {
            return Some(with_arguments(name, before));
        }
    }
    TERMINALS
        .iter()
        .find(|(name, _)| in_path(name).is_some())
        .map(|(name, before)| with_arguments(name, before))
}

fn with_arguments(name: &str, arguments: &[&str]) -> Vec<String> {
    std::iter::once(name)
        .chain(arguments.iter().copied())
        .map(String::from)
        .collect()
}

fn in_path(name: &str) -> Option<PathBuf> {
    if name.contains('/') {
        return Some(PathBuf::from(name)).filter(|path| path.is_file());
    }
    env::split_paths(&env::var_os("PATH")?)
        .map(|dir| dir.join(name))
        .find(|path| path.is_file())
}

/// Split an `Exec` value into words and fill in its field codes. The shell
/// opens no files, so most of them stand for nothing.
fn command_line(exec: &str, name: &str) -> Vec<String> {
    split(exec)
        .into_iter()
        .filter_map(|word| match word.as_str() {
            "%f" | "%F" | "%u" | "%U" | "%d" | "%D" | "%n" | "%N" | "%i" | "%k" | "%v" | "%m" => {
                None
            }
            _ => Some(word.replace("%c", name).replace("%%", "%")),
        })
        .collect()
}

fn split(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quoted = false;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                word.get_or_insert_default();
            }
            '\\' => word.get_or_insert_default().extend(chars.next()),
            c if c.is_whitespace() && !quoted => words.extend(word.take()),
            c => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_line_keeps_quoted_words_together() {
        assert_eq!(
            command_line(r#"env "A=b c" app --title "" --name %c %U"#, "My App"),
            ["env", "A=b c", "app", "--title", "", "--name", "My App"]
        );
        assert_eq!(command_line("app 100%%", ""), ["app", "100%"]);
    }
}
