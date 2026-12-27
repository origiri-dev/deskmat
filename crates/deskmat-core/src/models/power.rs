//! Ending the session, or the work of the machine.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerAction {
    Suspend,
    Reboot,
    LogOut,
    ShutDown,
    /// Reboot into the setup of the firmware.
    RebootToFirmware,
}
