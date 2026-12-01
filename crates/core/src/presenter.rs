use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HudItem {
    pub key: String,
    pub label: String,
    pub icon: Option<String>,
    pub is_group: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HudViewModel {
    pub title: String,
    pub breadcrumb: Vec<String>,
    pub items: Vec<HudItem>,
    pub visible: bool,
}

#[derive(Debug, Error)]
pub enum PresenterError {
    #[error("failed to render HUD: {0}")]
    RenderFailed(String),
}

pub trait HudPresenter {
    fn show(&mut self, model: &HudViewModel) -> Result<(), PresenterError>;
    fn update(&mut self, model: &HudViewModel) -> Result<(), PresenterError>;
    fn hide(&mut self) -> Result<(), PresenterError>;
    fn is_visible(&self) -> bool;
}
