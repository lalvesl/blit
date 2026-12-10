use blit::{Action, Actions, Context, InteractCx};

/// the kind of action assistive technology asked of this widget, if any
///
/// read the payload of [`Action::SetNumber`] and [`Action::SetText`] with [`blit::Ui::action`]
#[derive(Clone, Copy, Debug)]
pub struct Interact;

impl<C: Context> blit::Interact<C> for Interact {
    type State = ();
    type Response = Option<Actions>;

    fn update(&self, _: &mut (), cx: &mut InteractCx<'_, C::Scalar>) -> Option<Actions> {
        cx.action().map(Action::kind)
    }
}
