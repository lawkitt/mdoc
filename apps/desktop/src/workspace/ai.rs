//! AI apps in the window: Ask, the companion's content, deliveries and the
//! AI project, with the one owner (`WindowAi`) that holds them.
pub(super) mod ask;
pub(super) mod companion;
pub(super) mod deliveries;
pub(super) mod project;
pub(in crate::workspace) mod text;

/// The window's AI owner: what it holds while "AI connector (preview)" runs.
#[derive(Default)]
pub(super) struct WindowAi {
    /// The AI connector and its listener, while "AI connector (preview)"
    /// is on and the Vault is open.
    pub(in crate::workspace) connector: Option<crate::ai::connector::Running>,
    /// What the window knows of the AI project: the Project last viewed,
    /// the share prompt, the activity shown.
    pub(in crate::workspace) project: project::AiProject,
    /// Hears from the connector while it runs.
    pub(in crate::workspace) poll: Option<gpui::Task<()>>,
    /// Where notifications go, and the pickers they wait behind.
    pub(in crate::workspace) deliveries: deliveries::Deliveries,
    /// An Ask waiting for its Unfiled document's move.
    pub(in crate::workspace) ask: crate::ai::ask::Waiting,
}
