//! The ports as a frontend shows them (#344): the outline and the layouts, and for each port what its dialog says
//! beside what is plugged into it: the template it has in the active preset and the rules of the policy that name
//! it. The session thread puts them together from the listing it keeps and the active preset the services thread
//! tells it of, so a frontend's Ports page reads no other page's values.

use usbguard_gui_core::devices::Row;
use usbguard_gui_core::ports::dialog::TemplateView;
use usbguard_gui_core::ports::templates::{self, Applied};
use usbguard_gui_core::ports::{Layouts, Outline, PortId};
use usbguard_gui_core::rule::Document;
use usbguard_gui_core::rules_view;

/// What the dialog of one port says beside what is plugged into it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortDetail {
    pub port: PortId,
    /// The template the port has in the active preset; `None` for none, and without an active preset.
    pub template: Option<Applied>,
    /// The rules of the policy that name the port, as the last listing had them, in the policy's order.
    pub rules: Vec<rules_view::Row>,
}

/// The ports with what is in them (ADR 0013), the user's layouts (ADR 0016) and what each port's dialog says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PortsView {
    pub outline: Outline,
    pub layouts: Layouts,
    /// Why the last correction could not be saved, in the system's words.
    pub problem: Option<String>,
    /// The name of the active preset, which a port's template is written into ([`crate::Session::write_port_template`]);
    /// `None` when there is none, and no template can be written.
    pub preset: Option<String>,
    /// One for each port of the outline's tree, in its order.
    pub details: Vec<PortDetail>,
    /// The connected devices, which "Only devices I list" offers; [`usbguard_gui_core::ports::Entry::holds`] says
    /// which of them a port ticks at first.
    pub devices: Vec<Row>,
}

impl PortsView {
    /// What the dialog of the port `id` says; `None` for a port the outline does not have.
    #[must_use]
    pub fn detail(&self, id: &PortId) -> Option<&PortDetail> {
        self.details.iter().find(|detail| detail.port == *id)
    }

    /// The template the port `id` has in the active preset.
    #[must_use]
    pub fn template(&self, id: &PortId) -> Option<&Applied> {
        self.detail(id)?.template.as_ref()
    }

    /// What the dialog of the port `id` says of its template and offers: there is no template to write without an
    /// active preset; `idle` is whether no template waits for its answer.
    #[must_use]
    pub fn template_view(&self, id: &PortId, idle: bool) -> TemplateView {
        TemplateView::of(self.preset.as_deref(), self.template(id), idle)
    }

    /// The rules of the policy that name the port `id`.
    #[must_use]
    pub fn rules(&self, id: &PortId) -> &[rules_view::Row] {
        self.detail(id).map_or(&[], |detail| &detail.rules)
    }
}

/// The active preset as the ports are shown against it: the services thread tells the session thread of it
/// whenever its name or its rules change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TemplatePreset {
    pub name: String,
    pub document: Document,
}

/// What each port of `outline` says of the active preset `preset` and of the policy's `rules`.
pub fn details(
    outline: &Outline,
    preset: Option<&TemplatePreset>,
    rules: &[rules_view::Row],
) -> Vec<PortDetail> {
    outline
        .entries()
        .map(|entry| {
            let id = &entry.port.id;
            let via: Vec<String> = entry.port.via_ports().map(str::to_owned).collect();
            let names = entry.via_names();
            PortDetail {
                port: id.clone(),
                template: preset.and_then(|preset| templates::applied(&preset.document, id, &via)),
                rules: rules
                    .iter()
                    .filter(|row| row.names_port(&names))
                    .cloned()
                    .collect(),
            }
        })
        .collect()
}

#[cfg(test)]
#[path = "ports_view_tests.rs"]
pub mod tests;
