use blit::{FieldType, FormMeta, input::InputMode};

use super::*;

fn page(ui: Ui<'_>, submit: bool, clipped: bool) {
    let mut root = ui.layout(Column);
    for (name, field_type) in [("email", FieldType::Email), ("password", FieldType::Password)] {
        let mut field = root.child().item(0.0).ui();
        field.form_field(
            FormMeta::new("login", name)
                .field_type(field_type)
                .autocomplete(if name == "email" {
                    "username"
                } else {
                    "current-password"
                })
                .input_mode(InputMode::Email),
            "secret",
            (1, 3),
            false,
        );
        if clipped && name == "password" {
            field.clip();
        }
        field.insert(Fill('t', Size::new(40.0, 10.0)));
    }
    if submit {
        root.submit_form("login");
        root.submit_form("login");
    }
}

#[test]
fn fields_are_listed_with_their_layout() {
    let (mut tree, mut context) = tree(Size::new(100.0, 100.0));
    render(&mut tree, &mut context, |ui| page(ui, false, false));
    let fields: Vec<_> = tree.form_fields().collect();
    assert_eq!(fields.len(), 2);
    assert_eq!(fields[0].field.meta.name, "email");
    assert_eq!(fields[0].field.meta.autocomplete, "username");
    assert_eq!(fields[1].field.meta.field_type, FieldType::Password);
    assert_eq!(fields[1].field.value, "secret");
    assert_eq!(fields[1].field.selection, (1, 3));
    assert_eq!(fields[0].bounds.width, 40.0);
    assert!(fields[1].bounds.y >= fields[0].bounds.y + fields[0].bounds.height);
    assert!(fields.iter().all(|field| !field.inert));
    assert_eq!(fields[0].visible(), Some(fields[0].bounds));
}

#[test]
fn fields_are_per_build() {
    let (mut tree, mut context) = tree(Size::new(100.0, 100.0));
    render(&mut tree, &mut context, |ui| page(ui, false, false));
    render(&mut tree, &mut context, |ui| {
        ui.layout(Column)
            .child()
            .item(0.0)
            .ui()
            .insert(Fill('t', Size::new(10.0, 10.0)));
    });
    assert_eq!(tree.form_fields().count(), 0);
}

#[test]
fn a_submit_is_reported_once_per_build() {
    let (mut tree, mut context) = tree(Size::new(100.0, 100.0));
    render(&mut tree, &mut context, |ui| page(ui, true, false));
    assert_eq!(tree.form_submits(), ["login"]);
    render(&mut tree, &mut context, |ui| page(ui, false, false));
    assert!(tree.form_submits().is_empty());
}

#[test]
fn a_clipped_field_reports_its_clip() {
    let (mut tree, mut context) = tree(Size::new(100.0, 100.0));
    render(&mut tree, &mut context, |ui| page(ui, false, true));
    let fields: Vec<_> = tree.form_fields().collect();
    assert_eq!(fields[1].clip, fields[1].bounds);
    assert_eq!(fields[0].clip, Rect::new(0.0, 0.0, 100.0, 100.0));
}

#[test]
fn a_confirmation_is_reported_once_per_build() {
    let (mut tree, mut context) = tree(Size::new(100.0, 100.0));
    render(&mut tree, &mut context, |ui| {
        let mut root = ui.layout(Column);
        root.confirm_form("login");
        root.confirm_form("login");
    });
    assert_eq!(tree.form_confirms(), ["login"]);
    assert!(tree.form_submits().is_empty());
    render(&mut tree, &mut context, |ui| {
        ui.layout(Column);
    });
    assert!(tree.form_confirms().is_empty());
}
