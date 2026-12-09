//! Starting with Windows: the command line FrameCulprit registers, and how it recognises its own launch.

/// Passed by the sign-in launch, so FrameCulprit starts minimised instead of in front of whatever the user opens.
pub const AUTOSTART_ARG: &str = "--autostart";

/// The registry value name. The installer's uninstaller removes a Run value with the product name, so they match.
pub const VALUE_NAME: &str = "FrameCulprit";
/// The value name while the app was called Hitchwise (until 1.1.0).
pub const FORMER_VALUE_NAME: &str = "Hitchwise";

/// The Run-key command for `exe`: quoted, because install paths can contain spaces.
pub fn command_line(exe: &str) -> String {
    format!("\"{}\" {AUTOSTART_ARG}", exe.trim_matches('"'))
}

/// Whether this launch came from the Run key.
pub fn is_autostart<I: IntoIterator<Item = S>, S: AsRef<str>>(args: I) -> bool {
    args.into_iter().any(|a| a.as_ref() == AUTOSTART_ARG)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_line_is_quoted() {
        assert_eq!(
            command_line(r"C:\Users\Me\AppData\Local\FrameCulprit\frameculprit.exe"),
            r#""C:\Users\Me\AppData\Local\FrameCulprit\frameculprit.exe" --autostart"#
        );
        assert_eq!(command_line(r#""C:\a b\f.exe""#), r#""C:\a b\f.exe" --autostart"#, "no double quotes");
    }

    #[test]
    fn recognises_the_autostart_launch() {
        assert!(is_autostart(["frameculprit.exe", "--autostart"]));
        assert!(!is_autostart(["frameculprit.exe", "--relaunched"]));
    }
}
