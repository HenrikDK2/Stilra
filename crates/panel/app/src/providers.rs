#[derive(Clone, Copy, PartialEq)]
pub enum Workspace {
    Empty,
    Occupied,
    Active,
}
pub trait Workspaces {
    fn workspace(&self, index: usize) -> Workspace;
}
pub trait Windows {
    fn window(&self, id: &str) -> (bool, usize);
}
pub trait Status {
    fn available(&self, index: usize) -> bool;
}
pub struct Demo;
impl Workspaces for Demo {
    fn workspace(&self, index: usize) -> Workspace {
        match index {
            0 => Workspace::Active,
            1 | 3 => Workspace::Occupied,
            _ => Workspace::Empty,
        }
    }
}
impl Windows for Demo {
    fn window(&self, id: &str) -> (bool, usize) {
        match id {
            "foot" => (true, 1),
            "firefox" => (false, 2),
            _ => (false, 0),
        }
    }
}
impl Status for Demo {
    fn available(&self, index: usize) -> bool {
        index != 1
    }
}
