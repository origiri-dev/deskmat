//! The password: collecting it, and having PAM check it.

use std::ffi::{OsStr, OsString};
use std::io::stdin;
use std::path::Path;

use anyhow::{Context, Result, bail};
use nix::sys::termios::{LocalFlags, SetArg, tcgetattr, tcsetattr};
use nix::unistd::{User, getuid};
use nonstick::{
    AuthnFlags, ConversationAdapter, ErrorCode, Result as PamResult, Transaction,
    TransactionBuilder,
};
use zeroize::Zeroizing;

/// The configurations of PAM to use, the first one there is: one of its own,
/// else the one for logging in, which every system has.
const SERVICES: [&str; 2] = ["deskmat", "login"];
const SERVICE_DIRS: [&str; 2] = ["/etc/pam.d", "/usr/lib/pam.d"];

/// More than any password has. The room for it is taken at once: growing
/// would leave copies behind.
const LONGEST: usize = 1024;

/// What the user typed so far. It is wiped from memory when it goes.
pub struct Typed(Zeroizing<String>);

impl Typed {
    pub fn new() -> Self {
        Self(Zeroizing::new(String::with_capacity(LONGEST)))
    }

    /// Add the text of a key, unless it is one without any, like an arrow.
    pub fn add(&mut self, text: &str) {
        let is_text = !text.is_empty() && !text.chars().any(|c| c.is_control() || is_key(c));
        if is_text && self.0.len() + text.len() <= LONGEST {
            self.0.push_str(text);
        }
    }

    pub fn erase(&mut self) {
        self.0.pop();
    }

    pub fn count(&self) -> usize {
        self.0.chars().count()
    }

    /// Hand it over, and begin anew.
    pub fn take(&mut self) -> Zeroizing<String> {
        std::mem::replace(self, Self::new()).0
    }
}

/// Slint has the keys without a text in the private use area.
fn is_key(c: char) -> bool {
    ('\u{e000}'..='\u{f8ff}').contains(&c)
}

/// Checks passwords of the user whose session this is.
#[derive(Debug, Clone)]
pub struct Checker {
    service: String,
    pub user: String,
}

impl Checker {
    /// Fails if passwords could not be checked. The session must not be
    /// locked then: nothing could unlock it.
    pub fn new() -> Result<Self> {
        let user = User::from_uid(getuid())
            .context("The user cannot be looked up")?
            .context("The user does not exist")?
            .name;
        let Some(service) = SERVICES.into_iter().find(|service| {
            SERVICE_DIRS
                .iter()
                .any(|dir| Path::new(dir).join(service).is_file())
        }) else {
            bail!("PAM has no configuration to check passwords with");
        };
        let checker = Self {
            service: service.to_string(),
            user,
        };
        checker
            .begin(Zeroizing::default())
            .context("PAM does not start")?;
        Ok(checker)
    }

    /// Whether `password` is the user's. PAM takes its time for a wrong one.
    pub fn check(&self, password: Zeroizing<String>) -> Result<bool> {
        let answer = self
            .begin(password)
            .and_then(|mut transaction| transaction.authenticate(AuthnFlags::empty()));
        match answer {
            Ok(()) => Ok(true),
            Err(ErrorCode::AuthenticationError | ErrorCode::PermissionDenied) => Ok(false),
            Err(error) => Err(error).context("The password cannot be checked"),
        }
    }

    fn begin(&self, password: Zeroizing<String>) -> PamResult<impl Transaction> {
        TransactionBuilder::new_with_service(&self.service)
            .username(&self.user)
            .build(Answers(password).into_conversation())
    }
}

/// Ask for a password in the terminal, which does not show it.
pub fn ask() -> Result<Zeroizing<String>> {
    let input = stdin();
    let shows = tcgetattr(&input).context("There is no terminal to ask in")?;
    let mut hides = shows.clone();
    hides.local_flags.remove(LocalFlags::ECHO);

    eprint!("Password: ");
    tcsetattr(&input, SetArg::TCSAFLUSH, &hides)?;
    let mut line = Zeroizing::new(String::with_capacity(LONGEST));
    let read = input.read_line(&mut line);
    tcsetattr(&input, SetArg::TCSAFLUSH, &shows)?;
    eprintln!();
    read?;
    let length = line.trim_end_matches('\n').len();
    line.truncate(length);
    Ok(line)
}

/// Answers whatever PAM asks in secret with the password.
struct Answers(Zeroizing<String>);

impl ConversationAdapter for Answers {
    fn prompt(&self, _: impl AsRef<OsStr>) -> PamResult<OsString> {
        // It knows the user, and there is nobody to ask about anything else.
        Err(ErrorCode::ConversationError)
    }

    fn masked_prompt(&self, _: impl AsRef<OsStr>) -> PamResult<OsString> {
        Ok(OsString::from(self.0.as_str()))
    }

    fn error_msg(&self, message: impl AsRef<OsStr>) {
        tracing::warn!("PAM: {}", message.as_ref().display());
    }

    fn info_msg(&self, message: impl AsRef<OsStr>) {
        tracing::info!("PAM: {}", message.as_ref().display());
    }
}

#[cfg(test)]
mod tests {
    use slint::SharedString;
    use slint::platform::Key;

    use super::*;

    #[test]
    fn only_text_is_typed() {
        let mut typed = Typed::new();
        for key in [Key::Shift, Key::LeftArrow, Key::F1, Key::Tab, Key::Delete] {
            typed.add(&SharedString::from(key));
        }
        assert_eq!(typed.count(), 0);
        for text in ["a", " ", "é", "パ", ""] {
            typed.add(text);
        }
        assert_eq!(typed.count(), 4);
        typed.erase();
        assert_eq!(*typed.take(), "a é");
        assert_eq!(typed.count(), 0);
        typed.erase();
        assert_eq!(typed.count(), 0);
    }

    #[test]
    fn a_very_long_one_does_not_grow_its_room() {
        let mut typed = Typed::new();
        let room = typed.0.capacity();
        for _ in 0..LONGEST * 2 {
            typed.add("x");
        }
        assert_eq!(typed.count(), LONGEST);
        assert_eq!(typed.0.capacity(), room);
    }
}
