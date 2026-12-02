//! Discord's Message Requests page: pending conversations and spam directs.
use crate::{
	MessagingUi, design,
	friends::header_tab,
	icons::{self, Icon},
};
use client_core::{Command, State};
use egui::vec2;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Tab {
	#[default]
	Requests,
	Spam,
}

#[derive(Default)]
pub(super) struct MessageRequestsUi {
	pub(super) tab: Tab,
}

impl MessagingUi {
	pub(super) fn message_requests_page(
		&mut self,
		ui: &mut egui::Ui,
		state: &mut State,
		commands: &mut Vec<Command>,
	) {
		let colors = design::palette(ui);
		let language = self.language;
		let mut requests: Vec<_> = state
			.channels
			.iter()
			.filter(|channel| channel.guild.is_none() && state.message_request(channel.id))
			.collect();
		requests.sort_unstable_by_key(|channel| {
			std::cmp::Reverse((state.channel_activity(channel), channel.id))
		});
		let mut spam: Vec<_> = state
			.channels
			.iter()
			.filter(|channel| channel.guild.is_none() && state.spam_direct(channel.id))
			.collect();
		spam.sort_unstable_by_key(|channel| {
			std::cmp::Reverse((state.channel_activity(channel), channel.id))
		});

		egui::Frame::new()
			.inner_margin(egui::Margin::symmetric(16, 8))
			.show(ui, |ui| {
				ui.horizontal_wrapped(|ui| {
					ui.set_min_height(32.0);
					ui.spacing_mut().item_spacing.x = 8.0;
					icons::inline(ui, Icon::Inbox, 20.0, colors.muted);
					ui.label(
						design::semibold(
							ui,
							language.text("channel-list-heading-message-requests"),
							16.0,
						)
						.color(colors.text_strong),
					);
					let (rule, _) = ui.allocate_exact_size(vec2(17.0, 24.0), egui::Sense::hover());
					ui.painter().vline(
						rule.center().x,
						rule.y_range(),
						egui::Stroke::new(1.0, colors.border),
					);
					for (tab, title, count) in [
						(
							Tab::Requests,
							language.text("message-requests-requests"),
							None,
						),
						(
							Tab::Spam,
							language.text("message-requests-spam"),
							(!spam.is_empty()).then_some(spam.len()),
						),
					] {
						if header_tab(ui, &title, count, self.message_requests.tab == tab, false)
							.clicked()
						{
							self.message_requests.tab = tab;
						}
					}
				});
			});
		ui.separator();
		let (list, empty, detail) = match self.message_requests.tab {
			Tab::Requests => (
				&requests,
				"message-requests-empty",
				"message-requests-empty-detail",
			),
			Tab::Spam => (&spam, "message-requests-spam-empty", ""),
		};
		if list.is_empty() {
			ui.add_space(48.0);
			design::empty_state(
				ui,
				Icon::Inbox,
				&language.text(empty),
				&language.text(detail),
			);
			return;
		}
		let mut selected = None;
		let mut action = None;
		egui::Frame::new()
			.inner_margin(egui::Margin::symmetric(24, 16))
			.show(ui, |ui| {
				egui::ScrollArea::vertical()
					.auto_shrink([false, false])
					.show(ui, |ui| {
						ui.spacing_mut().item_spacing.y = 0.0;
						for channel in list.iter().copied() {
							let Some(user) = channel.recipients.first() else {
								continue;
							};
							let (rect, response) = ui.allocate_exact_size(
								vec2(ui.available_width(), 64.0),
								egui::Sense::click(),
							);
							if response.hovered() || response.has_focus() {
								ui.painter().rect_filled(rect, 8, colors.hover);
							}
							let avatar = egui::Rect::from_min_size(
								rect.left_top() + vec2(8.0, 12.0),
								egui::Vec2::splat(40.0),
							);
							self.avatars.show_plain(
								&mut ui.new_child(egui::UiBuilder::new().max_rect(avatar)),
								user,
								40.0,
								state.demo,
							);
							let name = state.user_display_name(user).to_owned();
							ui.painter().text(
								egui::pos2(avatar.right() + 12.0, rect.center().y - 8.0),
								egui::Align2::LEFT_CENTER,
								&name,
								egui::FontId::new(15.0, design::medium_family(ui.ctx())),
								colors.text_strong,
							);
							ui.painter().text(
								egui::pos2(avatar.right() + 12.0, rect.center().y + 8.0),
								egui::Align2::LEFT_CENTER,
								&user.name,
								egui::FontId::proportional(12.5),
								colors.muted,
							);
							let actions = egui::Rect::from_min_max(
								egui::pos2(rect.right() - 220.0, rect.top() + 16.0),
								egui::pos2(rect.right() - 8.0, rect.bottom() - 16.0),
							);
							let mut actions = ui.new_child(
								egui::UiBuilder::new()
									.max_rect(actions)
									.layout(egui::Layout::right_to_left(egui::Align::Center)),
							);
							actions.spacing_mut().item_spacing.x = 8.0;
							match self.message_requests.tab {
								Tab::Requests => {
									let ignore = design::button(
										&mut actions,
										&language.text("message-request-ignore"),
										design::ButtonKind::Neutral,
									);
									let accept = design::button(
										&mut actions,
										&language.text("message-request-accept"),
										design::ButtonKind::Outline,
									);
									if accept.clicked() {
										action = Some((channel.id, true, false));
									} else if ignore.clicked() {
										action = Some((channel.id, false, false));
									}
								}
								Tab::Spam => {
									actions
										.add_enabled_ui(false, |ui| {
											design::button(
												ui,
												&language.text("message-requests-report-spam"),
												design::ButtonKind::Danger,
											)
										})
										.inner
										.on_disabled_hover_text(
											language.text("message-requests-report-unavailable"),
										);
									let accept = design::button(
										&mut actions,
										&language.text("message-requests-accept-dm"),
										design::ButtonKind::Outline,
									);
									if accept.clicked() {
										action = Some((channel.id, true, true));
									}
								}
							}
							if response.clicked() {
								selected = Some(channel.id);
							}
							response.widget_info(|| {
								egui::WidgetInfo::labeled(egui::Role::Button, true, name.clone())
							});
						}
					});
			});
		drop(requests);
		drop(spam);
		if let Some(channel) = selected
			&& let Some(command) = state.select(channel)
		{
			commands.push(command);
		}
		if let Some((channel, accept, spam)) = action {
			let command = if spam {
				state.accept_spam_direct(channel)
			} else {
				state.resolve_message_request(channel, accept)
			};
			if let Some(command) = command {
				commands.push(command);
			}
		}
	}
}
