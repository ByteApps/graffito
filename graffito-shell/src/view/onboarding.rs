//! View state of the Slint `Onboarding` global (generated layout, hand-maintained).

/// View state of the Slint `Onboarding` global.
#[derive(Clone, Debug, PartialEq)]
pub struct OnboardingView {
    /// `in`.
    pub saved_key_present: bool,
}

impl Default for OnboardingView {
    fn default() -> Self {
        Self {
            saved_key_present: Default::default(),
        }
    }
}
