//! Friends overview using the retained relationship/presence state and existing user actions.
use crate::{
	MessagingUi, design,
	icons::{self, Icon},
	profiles, user_menu,
};
use client_core::{Command, State};
use egui::{Color32, RichText, vec2};

#[derive(Default)]
pub(super) struct Friends {
	pub(super) presence_warning_dismissed: Option<u64>,
	tab: Tab,
	query: String,
	username: String,
	outgoing: bool,
	list_key: Option<ListKey>,
	list_query: String,
	list: Box<[model::Id]>,
	#[cfg(feature = "demo")]
	focus_search: bool,
}

/// One friend in Active Now with the presence strings resolved for painting.
struct ActiveNowUser {
	user: model::User,
	status: Option<String>,
	clients: model::ClientPlatforms,
	streaming: bool,
	activity: Option<model::RichActivity>,
}

/// Everyone visible in one voice channel, kept together as Discord groups them.
struct ActiveNowVoice {
	guild: model::Id,
	channel: model::Id,
	members: Vec<ActiveNowUser>,
}

/// Friends sharing one activity, titled with all of their names.
struct ActiveNowActivity {
	activity: model::RichActivity,
	members: Vec<ActiveNowUser>,
}

fn active_now_elapsed(activity: &model::RichActivity) -> Option<String> {
	let start = activity.started_at?;
	let now = std::time::SystemTime::now()
		.duration_since(std::time::UNIX_EPOCH)
		.ok()?
		.as_millis() as u64;
	let seconds = now.saturating_sub(start) / 1000;
	Some(if seconds < 60 {
		"just now".to_owned()
	} else if seconds >= 86_400 {
		format!("{}d", seconds / 86_400)
	} else if seconds >= 3600 {
		format!("{}h", seconds / 3600)
	} else {
		format!("{}m", seconds / 60)
	})
}

fn active_now_names<'a>(
	state: &State,
	members: impl IntoIterator<Item = &'a ActiveNowUser>,
) -> String {
	let mut members = members.into_iter();
	let Some(first) = members.next() else {
		return String::new();
	};
	let first = state.user_display_name(&first.user).to_owned();
	let Some(second) = members.next() else {
		return first;
	};
	let second = state.user_display_name(&second.user).to_owned();
	let rest = members.count();
	match rest {
		0 => format!("{first} and {second}"),
		1 => format!("{first}, {second}, and 1 other"),
		rest => format!("{first}, {second}, and {rest} others"),
	}
}

fn active_now_text_width(ui: &egui::Ui, text: &str, size: f32, family: egui::FontFamily) -> f32 {
	ui.painter()
		.layout_no_wrap(
			text.to_owned(),
			egui::FontId::new(size, family),
			Color32::WHITE,
		)
		.size()
		.x
}

/// A single Discord row line that ends in an ellipsis instead of running under the artwork.
fn active_now_galley(
	ui: &egui::Ui,
	text: &str,
	size: f32,
	family: egui::FontFamily,
	color: Color32,
	width: f32,
) -> std::sync::Arc<egui::Galley> {
	let mut job = egui::text::LayoutJob::single_section(
		text.to_owned(),
		egui::TextFormat {
			font_id: egui::FontId::new(size, family),
			color,
			..Default::default()
		},
	);
	job.wrap = egui::text::TextWrapping {
		max_width: width.max(1.0),
		max_rows: 1,
		break_anywhere: true,
		overflow_character: Some('…'),
	};
	ui.fonts_mut(|fonts| fonts.layout_job(job))
}
#[derive(PartialEq, Eq)]
struct ListKey {
	generation: u64,
	relationships: u64,
	online: Option<(bool, u64)>,
	tab: Tab,
}
#[derive(Default, PartialEq, Eq, Clone, Copy)]
enum Tab {
	#[default]
	Online,
	All,
	Pending,
	Restricted,
	Add,
}
impl Friends {
	fn matches(&self, state: &State, user: &model::User, query: &str) -> bool {
		if self.tab == Tab::Online {
			let (status, _, _, _) = profiles::presence(state, user.id, None);
			if !matches!(status, Some("online" | "idle" | "dnd")) {
				return false;
			}
		}
		let username = if self.tab == Tab::Restricted {
			state
				.restricted_user(user.id)
				.map(|(_, name, _)| name.as_str())
		} else {
			state.friend_username(user.id)
		};
		query.is_empty()
			|| user.name.to_lowercase().contains(query)
			|| state.user_display_name(user).to_lowercase().contains(query)
			|| username.is_some_and(|name| name.to_lowercase().contains(query))
	}
	fn sync_list(&mut self, state: &State) -> bool {
		let key = ListKey {
			generation: state.generation,
			relationships: state.relationship_view(),
			online: (self.tab == Tab::Online)
				.then(|| (state.gateway_connected, state.direct_presence_epoch())),
			tab: self.tab,
		};
		if self.list_key.as_ref() == Some(&key) && self.list_query == self.query {
			return false;
		}
		let query = self.query.trim().to_lowercase();
		// ponytail: cold Online builds scan bounded presences; index only if rebuilds warrant it.
		let mut friends: Vec<_> = if self.tab == Tab::Restricted {
			state
				.restricted_users()
				.map(|(user, _, _)| user)
				.filter(|user| self.matches(state, user, &query))
				.collect()
		} else {
			state
				.friends()
				.filter(|user| self.matches(state, user, &query))
				.collect()
		};
		friends.sort_unstable_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
		// At most MAX_RELATIONSHIPS fixed-size IDs (32,000 bytes); no profiles retained.
		self.list = friends.into_iter().map(|user| user.id).collect();
		self.list_query = self.query.clone();
		self.list_key = Some(key);
		true
	}
}
impl MessagingUi {
	#[cfg(feature = "demo")]
	pub fn prepare_friends_sample(&mut self) {
		self.friends.tab = Tab::Online;
		self.friends.query.clear();
		self.friends.focus_search = true;
	}
	#[cfg(feature = "demo")]
	pub fn preview_friends_tab(&mut self, tab: &str) {
		self.friends.tab = match tab {
			"all" => Tab::All,
			"pending" => Tab::Pending,
			"blocked" => Tab::Restricted,
			"add" => Tab::Add,
			_ => Tab::Online,
		};
	}
	#[cfg(feature = "demo")]
	pub fn friends_sample_focused(&self, ctx: &egui::Context) -> bool {
		ctx.memory(|memory| memory.has_focus(egui::Id::unique("friends-search")))
	}
	fn add_friend_page(
		&mut self,
		ui: &mut egui::Ui,
		state: &mut State,
		commands: &mut Vec<Command>,
	) {
		let colors = design::palette(ui);
		let language = self.language;
		egui::Frame::new().inner_margin(24).show(ui, |ui| {
			ui.label(
				design::semibold(ui, language.text("friends-add"), 20.0).color(colors.text_strong),
			);
			ui.add(
				egui::Label::new(
					RichText::new(language.text("friends-add-description"))
						.size(14.0)
						.color(colors.muted),
				)
				.wrap(),
			);
			ui.add_space(16.0);
			design::label(ui, &language.text("friends-username"));
			let busy = state.user_action_pending();
			let enabled = !busy
				&& !self.friends.username.trim().is_empty()
				&& (state.demo
					|| (state.gateway_connected
						&& state.auth == client_core::auth::AuthState::Authenticated));
			let label = if busy {
				language.text("friends-sending")
			} else {
				language.text("friends-send-request")
			};
			let mut send = false;
			let mut field = |ui: &mut egui::Ui, width: f32| {
				ui.allocate_ui(vec2(width, 40.0), |ui| {
					let input = design::input(
						ui,
						egui::TextEdit::singleline(&mut self.friends.username)
							.align(egui::Align2::LEFT_CENTER)
							.hint_text(language.text("friends-enter-username"))
							.char_limit(33),
					);
					enabled
						&& input.lost_focus()
						&& ui.input(|input| input.key_pressed(egui::Key::Enter))
				})
				.inner
			};
			let action = |ui: &mut egui::Ui| {
				ui.add_enabled_ui(enabled, |ui| {
					design::button(ui, &label, design::ButtonKind::Primary)
				})
				.inner
				.clicked()
			};
			// The button sits beside the field when it fits and drops below it otherwise.
			let button = 170.0;
			if ui.available_width() >= 360.0 {
				ui.horizontal(|ui| {
					ui.spacing_mut().item_spacing.x = 8.0;
					send |= field(ui, ui.available_width() - button - 8.0);
					send |= action(ui);
				});
			} else {
				send |= field(ui, ui.available_width());
				ui.add_space(8.0);
				send |= action(ui);
			}
			if send && let Some(command) = state.add_friend(&self.friends.username) {
				commands.push(command);
			}
			if state.demo {
				design::hint(
					ui,
					&crate::i18n::translate(
						"friends-add-friend-page-offline-demo-actions-are-simulated",
					),
				);
			} else if !state.gateway_connected {
				design::hint(ui, &language.text("friends-reconnect"));
			}
			design::hint(ui, &language.text("friends-notes-unsupported"));
			design::divider(ui);
			ui.label(
				design::semibold(ui, language.text("friends-other-places"), 16.0)
					.color(colors.text_strong),
			);
			ui.add(
				egui::Label::new(
					RichText::new(language.text("friends-discover-description"))
						.size(14.0)
						.color(colors.muted),
				)
				.wrap(),
			);
			ui.add_space(8.0);
			ui.hyperlink_to(
				language.text("friends-explore-servers"),
				"https://discord.com/servers",
			);
		});
	}
	fn friend_requests_page(
		&mut self,
		ui: &mut egui::Ui,
		state: &mut State,
		commands: &mut Vec<Command>,
	) {
		let colors = design::palette(ui);
		let language = self.language;
		let mut resolve = None;
		egui::Frame::new()
			.inner_margin(egui::Margin::symmetric(24, 16))
			.show(ui, |ui| {
				let [incoming, outgoing] = [false, true].map(|outgoing| {
					state
						.pending_friends()
						.filter(|(_, _, incoming)| *incoming != outgoing)
						.count()
				});
				let labels = [
					format!("{} — {incoming}", language.text("friends-incoming")),
					format!("{} — {outgoing}", language.text("friends-outgoing")),
				];
				if let Some(index) = design::segmented(
					ui,
					&[&labels[0], &labels[1]],
					usize::from(self.friends.outgoing),
				) {
					self.friends.outgoing = index == 1;
				}
				ui.add_space(12.0);
				search(
					ui,
					&mut self.friends.query,
					egui::Id::unique("friend-requests-search"),
					&language.text("friends-search-requests"),
				);
				ui.add_space(16.0);
				let query = self.friends.query.trim().to_lowercase();
				let mut rows: Vec<_> = state
					.pending_friends()
					.filter(|(user, name, incoming)| {
						*incoming != self.friends.outgoing
							&& (user.name.to_lowercase().contains(&query)
								|| name.to_lowercase().contains(&query))
					})
					.collect();
				rows.sort_unstable_by(|a, b| a.0.name.cmp(&b.0.name).then(a.0.id.cmp(&b.0.id)));
				if rows.is_empty() {
					let title = if !state.friend_requests_known() {
						language.text("friends-requests-unavailable")
					} else if !query.is_empty() {
						language.text("friends-no-request-search")
					} else if self.friends.outgoing {
						language.text("friends-no-outgoing")
					} else {
						language.text("friends-no-incoming")
					};
					let detail = if query.is_empty() {
						language.text("friends-new-requests")
					} else {
						language.text("friends-try-different")
					};
					design::empty_state(ui, Icon::People, &title, &detail);
					return;
				}
				section_label(
					ui,
					design::eyebrow(
						ui,
						format!(
							"{} — {}",
							if self.friends.outgoing {
								language.text("friends-outgoing")
							} else {
								language.text("friends-incoming")
							},
							rows.len()
						),
						colors.muted,
					),
				);
				ui.add_space(8.0);
				ui.spacing_mut().item_spacing.y = 0.0;
				let enabled =
					!state.user_action_pending() && (state.demo || state.gateway_connected);
				let mut after_hot = false;
				self.scroll
					.attach(
						ui,
						"friend-requests",
						egui::ScrollArea::vertical().auto_shrink([false, false]),
					)
					.show_rows(ui, ROW, rows.len(), |ui, range| {
						for (user, name, incoming) in &rows[range] {
							ui.push_id(user.id.0, |ui| {
								// Requests have no conversation to open, so the row opens the
								// profile like member lists; the round buttons stay on top.
								let (rect, response, hot) =
									person_row(ui, after_hot, egui::Sense::click());
								after_hot = hot;
								let response =
									response.on_hover_cursor(egui::CursorIcon::PointingHand);
								response.widget_info(|| {
									egui::WidgetInfo::labeled(egui::Role::Button, true, &user.name)
								});
								self.profile.person_click(ui, &response, None, user);
								user_menu::show(
									&response,
									state,
									user,
									user_menu::Place::Nowhere,
									&mut self.profile,
									&mut self.user_action,
								);
								let actions = if *incoming { 2 } else { 1 };
								let layout = RowLayout::new(rect, actions);
								self.avatars.show_plain(
									&mut ui
										.new_child(egui::UiBuilder::new().max_rect(layout.avatar)),
									user,
									40.0,
									state.demo,
								);
								let mut text =
									ui.new_child(egui::UiBuilder::new().max_rect(layout.text));
								text.spacing_mut().item_spacing.y = 1.0;
								text.add(
									egui::Label::new(
										design::semibold(ui, state.user_display_name(user), 15.0)
											.color(colors.text_strong),
									)
									.truncate(),
								);
								text.add(
									egui::Label::new(
										RichText::new(if *incoming {
											format!(
												"{name} · {}",
												language.text("friends-incoming-request")
											)
										} else {
											format!(
												"{name} · {}",
												language.text("friends-outgoing-request")
											)
										})
										.size(13.0)
										.color(colors.muted),
									)
									.truncate(),
								);
								let mut row = ui.new_child(
									egui::UiBuilder::new()
										.max_rect(layout.actions)
										.layout(egui::Layout::left_to_right(egui::Align::Center)),
								);
								row.spacing_mut().item_spacing.x = ACTION_GAP;
								row.add_enabled_ui(enabled, |ui| {
									ui.spacing_mut().item_spacing.x = ACTION_GAP;
									let reject_label = language.text(if *incoming {
										"friends-decline-request"
									} else {
										"friends-cancel-request"
									});
									if *incoming
										&& round_action(
											ui,
											Icon::Check,
											&language.text("friends-accept-request"),
											colors.positive,
										)
										.clicked()
									{
										resolve = Some((user.id, true));
									}
									if round_action(ui, Icon::Close, &reject_label, colors.danger)
										.clicked()
									{
										resolve = Some((user.id, false));
									}
								});
							});
						}
					});
			});
		if let Some((user, accept)) = resolve
			&& let Some(command) = state.resolve_friend_request(user, accept)
		{
			commands.push(command);
		}
	}
	/// Discord's right-hand Active Now column: compact rows grouped by voice channel and
	/// shared activity, with game artwork and live previews.
	fn active_now_panel(
		&mut self,
		ui: &mut egui::Ui,
		state: &mut State,
		commands: &mut Vec<Command>,
	) {
		let colors = design::palette(ui);
		let language = self.language;
		ui.label(
			design::semibold(ui, language.text("friends-active-now"), 20.0)
				.color(colors.text_strong),
		);
		ui.add_space(12.0);
		let mut voices: Vec<ActiveNowVoice> = Vec::new();
		let mut activities: Vec<ActiveNowActivity> = Vec::new();
		for id in self.friends.list.iter().copied() {
			let Some(user) = state.friend(id).cloned() else {
				continue;
			};
			let (status, _custom, present, clients) = profiles::presence(state, id, None);
			let activity = present.first().cloned();
			let roster = state
				.voice
				.roster
				.iter()
				.find(|entry| entry.participant.user == id && state.can_view(entry.channel));
			let dm_call = state
				.voice
				.dm_call_participants()
				.find_map(|(channel, people)| {
					people
						.iter()
						.find(|participant| participant.user == id)
						.map(|participant| (channel, participant))
				});
			let member = ActiveNowUser {
				user,
				status: status.map(str::to_owned),
				clients,
				streaming: roster.is_some_and(|entry| entry.participant.streaming)
					|| dm_call.is_some_and(|(_, participant)| participant.streaming),
				activity,
			};
			if let Some(entry) = roster {
				if let Some(group) = voices
					.iter_mut()
					.find(|group| group.guild == entry.guild && group.channel == entry.channel)
				{
					group.members.push(member);
				} else {
					voices.push(ActiveNowVoice {
						guild: entry.guild,
						channel: entry.channel,
						members: vec![member],
					});
				}
			} else if let Some((channel, _)) = dm_call {
				if let Some(group) = voices
					.iter_mut()
					.find(|group| group.guild.0 == 0 && group.channel == channel)
				{
					group.members.push(member);
				} else {
					voices.push(ActiveNowVoice {
						guild: model::Id(0),
						channel,
						members: vec![member],
					});
				}
			} else if let Some(activity) = member.activity.clone() {
				// Friends sharing one game share one card, as Discord lists them together.
				let same = activities.iter_mut().find(|group| {
					group.activity.kind == activity.kind
						&& group.activity.name == activity.name
						&& group.activity.image.as_ref().map(|image| image.key())
							== activity.image.as_ref().map(|image| image.key())
				});
				if let Some(group) = same {
					group.members.push(member);
				} else {
					activities.push(ActiveNowActivity {
						activity,
						members: vec![member],
					});
				}
			}
		}
		voices.sort_by_key(|a| std::cmp::Reverse(a.members.len()));
		ui.spacing_mut().item_spacing.y = 16.0;
		for group in &voices {
			self.active_now_voice_card(ui, state, commands, group);
		}
		for group in &activities {
			self.active_now_activity_card(ui, state, commands, group);
		}
		if voices.is_empty() && activities.is_empty() {
			ui.label(
				egui::RichText::new(language.text("friends-active-now-empty"))
					.size(13.0)
					.color(colors.muted),
			);
		}
	}

	/// One voice-channel card: the member names on top, then the server and channel with the
	/// member avatars in Discord's darker detail row.
	fn active_now_voice_card(
		&mut self,
		ui: &mut egui::Ui,
		state: &mut State,
		commands: &mut Vec<Command>,
		group: &ActiveNowVoice,
	) {
		let colors = design::palette(ui);
		let language = self.language;
		let width = ui.available_width();
		let regular: Vec<&ActiveNowUser> = group
			.members
			.iter()
			.filter(|member| !member.streaming)
			.collect();
		let streamers: Vec<&ActiveNowUser> = group
			.members
			.iter()
			.filter(|member| member.streaming)
			.collect();
		// Discord counts every friend in the channel, including a streamer who also gets
		// their own preview card below.
		let members: Vec<&ActiveNowUser> = if regular.is_empty() {
			Vec::new()
		} else {
			group.members.iter().collect()
		};
		if let Some(first) = members.first() {
			let height = 66.0 + 56.0;
			let (rect, response) =
				ui.allocate_exact_size(vec2(width, height), egui::Sense::hover());
			// See active_now_activity_card: keep positioned children off the panel cursor.
			let mut card_ui = ui.new_child(egui::UiBuilder::new().max_rect(rect));
			let ui = &mut card_ui;
			let hover = ui.ctx().animate_bool_with_time(
				ui.scope_id()
					.with(("active-now-voice-hover", first.user.id)),
				response.hovered(),
				0.12,
			);
			let top_fill = design::mix(colors.raised, egui::Color32::WHITE, 0.035);
			let lower_fill = design::mix(colors.raised, colors.base, 0.05);
			if hover > 0.0 {
				ui.painter().rect_filled(
					rect.translate(egui::vec2(0.0, 1.0)).expand(1.0),
					13,
					egui::Color32::from_black_alpha((hover * 20.0) as u8),
				);
			}
			ui.painter().rect_filled(
				rect,
				12,
				design::mix(top_fill, egui::Color32::WHITE, 0.055 * hover),
			);
			let lower = egui::Rect::from_min_max(
				egui::pos2(rect.left(), rect.top() + 66.0),
				rect.right_bottom(),
			);
			ui.painter().rect_filled(
				lower,
				egui::CornerRadius {
					nw: 0,
					ne: 0,
					sw: 12,
					se: 12,
				},
				design::mix(lower_fill, egui::Color32::WHITE, 0.04 * hover),
			);
			ui.painter().hline(
				egui::Rangef::new(rect.left(), rect.right()),
				rect.top() + 66.0,
				egui::Stroke::new(1.0, colors.border),
			);
			let header = egui::Rect::from_min_size(rect.min, egui::vec2(width, 66.0));
			let avatar = egui::Rect::from_min_size(
				egui::pos2(header.left() + 12.0, header.center().y - 16.0),
				egui::Vec2::splat(32.0),
			);
			ui.scope_builder(egui::UiBuilder::new().max_rect(avatar), |ui| {
				self.avatars.show_quiet(ui, &first.user, 32.0, state.demo);
			});
			if let Some(status) =
				profiles::shown_status(state, first.user.id, first.status.as_deref())
			{
				profiles::presence_badge(ui, avatar, status, first.clients, top_fill);
			}
			let names = active_now_names(state, members.iter().copied());
			let header_subtitle = "In a Voice Channel";
			let text_left = header.left() + 56.0;
			let text_width = ((header.right() - 12.0) - text_left).max(24.0);
			let painter = ui.painter().with_clip_rect(egui::Rect::from_min_max(
				egui::pos2(text_left, header.top() + 4.0),
				egui::pos2(header.right() - 12.0, header.bottom() - 4.0),
			));
			let name_font = design::semibold_family(ui.ctx());
			let shown: Vec<(model::Id, String)> = members
				.iter()
				.take(2)
				.map(|member| {
					(
						member.user.id,
						state.user_display_name(&member.user).to_owned(),
					)
				})
				.collect();
			let mut segments: Vec<(String, Option<model::Id>)> = Vec::new();
			if let Some((id, name)) = shown.first() {
				segments.push((name.clone(), Some(*id)));
			}
			if let Some((id, name)) = shown.get(1) {
				segments.push((
					if members.len() > 2 { ", " } else { " and " }.to_owned(),
					None,
				));
				segments.push((name.clone(), Some(*id)));
			}
			if members.len() > 2 {
				let others = members.len() - 2;
				segments.push((
					format!(", and {others} other{}", if others == 1 { "" } else { "s" }),
					None,
				));
			}
			let total: f32 = segments
				.iter()
				.map(|(text, _)| active_now_text_width(ui, text, 14.0, name_font.clone()))
				.sum();
			if total <= text_width {
				let mut x = text_left;
				for (text, id) in &segments {
					let galley = active_now_galley(
						ui,
						text,
						14.0,
						name_font.clone(),
						colors.text_strong,
						text_width,
					);
					let width = galley.size().x;
					painter.galley(
						egui::pos2(x, header.center().y - 16.0),
						galley,
						colors.text_strong,
					);
					if let Some(id) = id {
						let hit = egui::Rect::from_min_size(
							egui::pos2(x, header.center().y - 17.0),
							egui::vec2(width, 18.0),
						);
						let name_response = ui.interact(
							hit,
							ui.scope_id().with(("active-now-name", id)),
							egui::Sense::click(),
						);
						if name_response.hovered() {
							ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
							painter.hline(
								egui::Rangef::new(x, x + width),
								header.center().y + 2.0,
								egui::Stroke::new(1.0, colors.text_strong),
							);
						}
						if name_response.clicked() {
							self.open_active_now_dm(state, commands, *id);
						}
					}
					x += width;
				}
			} else {
				let title =
					active_now_galley(ui, &names, 14.0, name_font, colors.text_strong, text_width);
				painter.galley(
					egui::pos2(text_left, header.center().y - 16.0),
					title,
					colors.text_strong,
				);
			}
			let subtitle_galley = active_now_galley(
				ui,
				header_subtitle,
				12.0,
				egui::FontFamily::Proportional,
				colors.muted,
				text_width,
			);
			painter.galley(
				egui::pos2(text_left, header.center().y + 1.0),
				subtitle_galley,
				colors.muted,
			);
			let detail = lower.shrink2(egui::vec2(12.0, 0.0));
			let icon = egui::Rect::from_min_size(
				egui::pos2(detail.left(), detail.center().y - 16.0),
				egui::Vec2::splat(32.0),
			);
			ui.painter()
				.circle_filled(icon.center(), 16.0, colors.hover);
			icons::paint(
				ui.painter(),
				Icon::Headphones,
				egui::Rect::from_center_size(icon.center(), egui::Vec2::splat(16.0)),
				colors.text_strong,
			);
			let guild_name = state
				.guilds
				.iter()
				.find(|guild| guild.id == group.guild)
				.map(|guild| guild.name.clone());
			let channel_name = state
				.channel(group.channel)
				.map(|channel| channel.name.clone())
				.unwrap_or_else(|| language.text("member-in-voice"));
			let title = guild_name.clone().unwrap_or_else(|| channel_name.clone());
			let subtitle = if group.guild.0 == 0 {
				language.text("member-in-voice")
			} else {
				channel_name
			};
			let mut right = detail.right();
			let mut avatars_left = detail.right();
			for member in members.iter().rev().take(5) {
				right -= 22.0;
				let rect = egui::Rect::from_min_size(
					egui::pos2(right, detail.center().y - 11.0),
					egui::Vec2::splat(22.0),
				);
				ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
					self.avatars.show_quiet(ui, &member.user, 22.0, state.demo);
				});
				ui.painter()
					.circle_stroke(rect.center(), 11.0, egui::Stroke::new(1.0, lower_fill));
				avatars_left = right;
				right -= 4.0;
			}
			let detail_left = icon.right() + 10.0;
			let detail_width = ((avatars_left - 8.0) - detail_left).max(24.0);
			let detail_painter = ui.painter().with_clip_rect(egui::Rect::from_min_max(
				egui::pos2(detail_left, detail.top() + 4.0),
				egui::pos2(
					(avatars_left - 8.0).max(detail_left + 24.0),
					detail.bottom() - 4.0,
				),
			));
			let title = active_now_galley(
				ui,
				&title,
				13.0,
				design::semibold_family(ui.ctx()),
				colors.text_strong,
				detail_width,
			);
			detail_painter.galley(
				egui::pos2(detail_left, detail.center().y - 15.0),
				title,
				colors.text_strong,
			);
			let icon_left = detail_left;
			icons::paint(
				ui.painter(),
				Icon::Headphones,
				egui::Rect::from_center_size(
					egui::pos2(icon_left + 6.0, detail.center().y + 7.0),
					egui::Vec2::splat(12.0),
				),
				colors.muted,
			);
			let subtitle = active_now_galley(
				ui,
				&subtitle,
				12.0,
				egui::FontFamily::Proportional,
				colors.muted,
				(detail_width - 16.0).max(24.0),
			);
			detail_painter.galley(
				egui::pos2(detail_left + 16.0, detail.center().y + 1.0),
				subtitle,
				colors.muted,
			);
			let channel_response = ui.interact(
				lower,
				ui.scope_id()
					.with(("active-now-voice-channel", group.channel)),
				egui::Sense::click(),
			);
			if channel_response.hovered() {
				ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
			}
			if channel_response.clicked() {
				if let Some(command) = state.select(group.channel) {
					commands.push(command);
				}
				if group.guild.0 != 0 {
					self.voice_join = Some(group.channel);
				}
			}
			response.widget_info(|| {
				egui::WidgetInfo::labeled(
					egui::Role::Button,
					true,
					format!("{names} {header_subtitle}"),
				)
			});
		}
		for member in streamers {
			self.active_now_stream_card(ui, state, commands, group, member);
		}
	}

	/// Discord's live card: the friend's header, then a full-width 16:9 capture of the
	/// shared screen. The capture is the point of this card; a placeholder keeps its
	/// space while the preview loads.
	fn active_now_stream_card(
		&mut self,
		ui: &mut egui::Ui,
		state: &mut State,
		commands: &mut Vec<Command>,
		group: &ActiveNowVoice,
		member: &ActiveNowUser,
	) {
		if let Some(command) =
			state.ensure_active_now_preview(group.guild, group.channel, member.user.id)
		{
			commands.push(command);
		}
		let colors = design::palette(ui);
		let top_fill = design::mix(colors.raised, egui::Color32::WHITE, 0.035);
		let width = ui.available_width();
		let preview_width = (width - 20.0).max(80.0);
		let preview_height = (preview_width * 9.0 / 16.0).clamp(110.0, 210.0);
		let header_height = 66.0;
		let gap = 10.0;
		let bottom_pad = 10.0;
		let height = header_height + gap + preview_height + bottom_pad;
		let (rect, response) = ui.allocate_exact_size(vec2(width, height), egui::Sense::click());
		// See active_now_activity_card: keep positioned children off the panel cursor.
		let mut card_ui = ui.new_child(egui::UiBuilder::new().max_rect(rect));
		let ui = &mut card_ui;
		let hover = ui.ctx().animate_bool_with_time(
			ui.scope_id()
				.with(("active-now-stream-hover", member.user.id)),
			response.hovered(),
			0.12,
		);
		ui.painter().rect_filled(
			rect,
			12,
			design::mix(top_fill, egui::Color32::WHITE, 0.055 * hover),
		);
		let header = egui::Rect::from_min_size(rect.min, egui::vec2(width, header_height));
		let avatar = egui::Rect::from_min_size(
			egui::pos2(header.left() + 12.0, header.center().y - 16.0),
			egui::Vec2::splat(32.0),
		);
		ui.scope_builder(egui::UiBuilder::new().max_rect(avatar), |ui| {
			self.avatars.show_quiet(ui, &member.user, 32.0, state.demo);
		});
		if let Some(status) =
			profiles::shown_status(state, member.user.id, member.status.as_deref())
		{
			profiles::presence_badge(ui, avatar, status, member.clients, top_fill);
		}
		let live = egui::Rect::from_min_size(
			egui::pos2(header.right() - 52.0, header.center().y - 9.0),
			egui::vec2(40.0, 18.0),
		);
		ui.painter().rect_filled(live, 4, colors.danger);
		ui.painter().text(
			live.center(),
			egui::Align2::CENTER_CENTER,
			"LIVE",
			egui::FontId::new(10.0, design::semibold_family(ui.ctx())),
			egui::Color32::WHITE,
		);
		let name = state.user_display_name(&member.user);
		let text_left = header.left() + 56.0;
		let text_width = ((live.left() - 8.0) - text_left).max(24.0);
		let painter = ui.painter().with_clip_rect(egui::Rect::from_min_max(
			egui::pos2(text_left, header.top() + 4.0),
			egui::pos2(live.left() - 8.0, header.bottom() - 4.0),
		));
		let title = active_now_galley(
			ui,
			name,
			14.0,
			design::semibold_family(ui.ctx()),
			colors.text_strong,
			text_width,
		);
		painter.galley(
			egui::pos2(text_left, header.center().y - 16.0),
			title,
			colors.text_strong,
		);
		let sharing = active_now_galley(
			ui,
			"Sharing their screen",
			12.0,
			egui::FontFamily::Proportional,
			colors.muted,
			text_width,
		);
		painter.galley(
			egui::pos2(text_left, header.center().y + 1.0),
			sharing,
			colors.muted,
		);
		let preview = egui::Rect::from_min_size(
			egui::pos2(rect.left() + 10.0, header.bottom() + gap),
			egui::vec2(preview_width, preview_height),
		);
		let preview_state = state.active_now_preview(group.guild, group.channel, member.user.id);
		let url = preview_state.and_then(|preview| preview.url.as_deref());
		let placeholder = if preview_state.is_some_and(|preview| preview.error.is_some()) {
			"Preview unavailable"
		} else {
			"Loading preview."
		};
		ui.scope_builder(egui::UiBuilder::new().max_rect(preview), |ui| {
			ui.set_clip_rect(preview);
			if let Some(url) = url {
				self.avatars.show_cover(
					ui,
					Some(format!("embed:{url}")),
					preview.size(),
					state.demo,
					"Sharing their screen",
				);
			} else {
				ui.painter().rect_filled(preview, 8, colors.base);
				icons::paint(
					ui.painter(),
					Icon::ScreenShare,
					egui::Rect::from_center_size(
						preview.center() - egui::vec2(0.0, 10.0),
						egui::Vec2::splat(34.0),
					),
					colors.muted,
				);
				ui.painter().text(
					preview.center() + egui::vec2(0.0, 20.0),
					egui::Align2::CENTER_CENTER,
					placeholder,
					egui::FontId::proportional(12.0),
					colors.muted,
				);
			}
		});
		ui.painter().rect_stroke(
			preview,
			8,
			egui::Stroke::new(1.0, colors.border),
			egui::StrokeKind::Inside,
		);
		response.widget_info(|| {
			egui::WidgetInfo::labeled(
				egui::Role::Button,
				true,
				format!("{name} Sharing their screen"),
			)
		});
		if response.clicked() {
			self.open_active_now_dm(state, commands, member.user.id);
		}
	}

	/// One activity card: the friend on top, then the game art, game name and person count
	/// in Discord's darker detail row.
	fn active_now_activity_card(
		&mut self,
		ui: &mut egui::Ui,
		state: &mut State,
		commands: &mut Vec<Command>,
		group: &ActiveNowActivity,
	) {
		let colors = design::palette(ui);
		let width = ui.available_width();
		let Some(first) = group.members.first() else {
			return;
		};
		let activity = &group.activity;
		let spotify = activity.kind == 2;
		let height = 66.0 + 56.0;
		let (rect, response) = ui.allocate_exact_size(vec2(width, height), egui::Sense::click());
		// Positioned artwork and badges below allocate space on their own. Draw the card in a
		// child so those allocations cannot rewind the panel's cursor over the next card.
		let mut card_ui = ui.new_child(egui::UiBuilder::new().max_rect(rect));
		let ui = &mut card_ui;
		let hover = ui.ctx().animate_bool_with_time(
			ui.scope_id()
				.with(("active-now-activity-hover", first.user.id)),
			response.hovered(),
			0.12,
		);
		let top_fill = design::mix(colors.raised, egui::Color32::WHITE, 0.035);
		let lower_fill = design::mix(colors.raised, colors.base, 0.05);
		if hover > 0.0 {
			ui.painter().rect_filled(
				rect.translate(egui::vec2(0.0, 1.0)).expand(1.0),
				13,
				egui::Color32::from_black_alpha((hover * 20.0) as u8),
			);
		}
		ui.painter().rect_filled(
			rect,
			12,
			design::mix(top_fill, egui::Color32::WHITE, 0.055 * hover),
		);
		let lower = egui::Rect::from_min_max(
			egui::pos2(rect.left(), rect.top() + 66.0),
			rect.right_bottom(),
		);
		ui.painter().rect_filled(
			lower,
			egui::CornerRadius {
				nw: 0,
				ne: 0,
				sw: 12,
				se: 12,
			},
			design::mix(lower_fill, egui::Color32::WHITE, 0.04 * hover),
		);
		ui.painter().hline(
			egui::Rangef::new(rect.left(), rect.right()),
			rect.top() + 66.0,
			egui::Stroke::new(1.0, colors.border),
		);
		let header = egui::Rect::from_min_size(rect.min, egui::vec2(width, 66.0));
		let avatar = egui::Rect::from_min_size(
			egui::pos2(header.left() + 12.0, header.center().y - 16.0),
			egui::Vec2::splat(32.0),
		);
		ui.scope_builder(egui::UiBuilder::new().max_rect(avatar), |ui| {
			self.avatars.show_quiet(ui, &first.user, 32.0, state.demo);
		});
		if let Some(status) = profiles::shown_status(state, first.user.id, first.status.as_deref())
		{
			profiles::presence_badge(ui, avatar, status, first.clients, top_fill);
		}
		let small_art = egui::Rect::from_min_size(
			egui::pos2(header.right() - 44.0, header.center().y - 16.0),
			egui::Vec2::splat(32.0),
		);
		self.active_now_activity_art(ui, state, activity, small_art);
		let names = active_now_names(state, group.members.iter());
		let subtitle = if spotify {
			crate::i18n::translate("profiles-activity-card-listening-to-spotify")
		} else {
			// Discord names the verb ("Playing X") under the person, not the bare game.
			let summary = profiles::subtitle(None, std::slice::from_ref(activity))
				.unwrap_or_else(|| activity.name.clone());
			match active_now_elapsed(activity) {
				Some(elapsed) => format!("{summary} – {elapsed}"),
				None => summary,
			}
		};
		let text_left = header.left() + 56.0;
		let text_width = ((small_art.left() - 8.0) - text_left).max(24.0);
		let painter = ui.painter().with_clip_rect(egui::Rect::from_min_max(
			egui::pos2(text_left, header.top() + 4.0),
			egui::pos2(small_art.left() - 8.0, header.bottom() - 4.0),
		));
		let title = active_now_galley(
			ui,
			&names,
			14.0,
			design::semibold_family(ui.ctx()),
			colors.text_strong,
			text_width,
		);
		painter.galley(
			egui::pos2(text_left, header.center().y - 16.0),
			title,
			colors.text_strong,
		);
		let subtitle_galley = active_now_galley(
			ui,
			&subtitle,
			12.0,
			egui::FontFamily::Proportional,
			colors.muted,
			text_width,
		);
		painter.galley(
			egui::pos2(text_left, header.center().y + 1.0),
			subtitle_galley,
			colors.muted,
		);
		let detail = lower.shrink2(egui::vec2(12.0, 0.0));
		let large_art = egui::Rect::from_min_size(
			egui::pos2(detail.left(), detail.center().y - 16.0),
			egui::Vec2::splat(32.0),
		);
		self.active_now_activity_art(ui, state, activity, large_art);
		let count = group.members.len().max(1);
		let (detail_title, detail_subtitle, show_avatars) = if spotify {
			let track = activity
				.details
				.as_deref()
				.filter(|detail| !detail.is_empty())
				.unwrap_or(activity.name.as_str())
				.to_owned();
			let artist = activity
				.state
				.as_deref()
				.filter(|state| !state.is_empty())
				.map(str::to_owned);
			(track, artist, false)
		} else {
			(
				activity.name.clone(),
				Some(if count == 1 {
					"1 Person".to_owned()
				} else {
					format!("{count} People")
				}),
				true,
			)
		};
		let mut right = detail.right();
		let mut avatars_left = detail.right();
		if show_avatars {
			for member in group.members.iter().rev().take(4) {
				right -= 22.0;
				let rect = egui::Rect::from_min_size(
					egui::pos2(right, detail.center().y - 11.0),
					egui::Vec2::splat(22.0),
				);
				ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
					self.avatars.show_quiet(ui, &member.user, 22.0, state.demo);
				});
				ui.painter()
					.circle_stroke(rect.center(), 11.0, egui::Stroke::new(1.0, lower_fill));
				avatars_left = right;
				right -= 4.0;
			}
		}
		let detail_left = large_art.right() + 10.0;
		let detail_width = ((avatars_left - 8.0) - detail_left).max(24.0);
		let detail_painter = ui.painter().with_clip_rect(egui::Rect::from_min_max(
			egui::pos2(detail_left, detail.top() + 4.0),
			egui::pos2(
				(avatars_left - 8.0).max(detail_left + 24.0),
				detail.bottom() - 4.0,
			),
		));
		let detail_title = active_now_galley(
			ui,
			&detail_title,
			13.0,
			design::semibold_family(ui.ctx()),
			colors.text_strong,
			detail_width,
		);
		detail_painter.galley(
			egui::pos2(detail_left, detail.center().y - 15.0),
			detail_title,
			colors.text_strong,
		);
		if let Some(subtitle) = &detail_subtitle {
			let subtitle_galley = active_now_galley(
				ui,
				subtitle,
				12.0,
				egui::FontFamily::Proportional,
				colors.muted,
				detail_width,
			);
			detail_painter.galley(
				egui::pos2(detail_left, detail.center().y + 1.0),
				subtitle_galley,
				colors.muted,
			);
		}
		response.widget_info(|| {
			egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{names} {subtitle}"))
		});
		if response.clicked() {
			self.open_active_now_dm(state, commands, first.user.id);
		}
	}

	fn active_now_activity_art(
		&mut self,
		ui: &mut egui::Ui,
		state: &State,
		activity: &model::RichActivity,
		rect: egui::Rect,
	) {
		if let Some(image) = &activity.image {
			ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
				self.avatars.show_cover(
					ui,
					Some(image.key()),
					rect.size(),
					state.demo,
					&activity.name,
				);
			});
		} else {
			ui.painter().rect_filled(rect, 8, design::palette(ui).hover);
			icons::paint(
				ui.painter(),
				if activity.kind == 2 {
					Icon::Spotify
				} else {
					Icon::GameController
				},
				rect.shrink(rect.width() * 0.22),
				design::palette(ui).muted,
			);
		}
	}

	fn open_active_now_dm(
		&mut self,
		state: &mut State,
		commands: &mut Vec<Command>,
		id: model::Id,
	) {
		if let Some(command) = state.open_friend_dm(id) {
			commands.push(command);
		}
	}

	/// Draws the Friends page: its tabs with the incoming request count on Pending, the selected
	/// list and its actions.
	pub(super) fn friends_page(
		&mut self,
		ui: &mut egui::Ui,
		state: &mut State,
		commands: &mut Vec<Command>,
	) {
		let colors = design::palette(ui);
		let language = self.language;
		egui::Frame::new()
			.inner_margin(egui::Margin::symmetric(16, 8))
			.show(ui, |ui| {
				ui.horizontal_wrapped(|ui| {
					ui.set_min_height(32.0);
					ui.spacing_mut().item_spacing.x = 8.0;
					icons::inline(ui, Icon::People, 20.0, colors.muted);
					ui.label(
						design::semibold(ui, language.text("friends"), 16.0)
							.color(colors.text_strong),
					);
					let (rule, _) = ui.allocate_exact_size(vec2(17.0, 24.0), egui::Sense::hover());
					ui.painter().vline(
						rule.center().x,
						rule.y_range(),
						egui::Stroke::new(1.0, colors.border),
					);
					for (tab, title) in [
						(Tab::Online, language.text("friends-online")),
						(Tab::All, language.text("friends-all")),
						(Tab::Pending, language.text("friends-pending")),
						(Tab::Restricted, language.text("friends-blocked-ignored")),
						(Tab::Add, language.text("friends-add")),
					] {
						let count = (tab == Tab::Pending)
							.then(|| {
								state
									.pending_friends()
									.filter(|(_, _, incoming)| *incoming)
									.count()
							})
							.filter(|count| {
								*count > 0
									&& !crate::interface_tweaks::on(
										ui.ctx(),
										extensions::InterfaceTweak::HiddenRequestCounts,
									)
							});
						if header_tab(ui, &title, count, self.friends.tab == tab, tab == Tab::Add)
							.clicked() && self.friends.tab != tab
						{
							self.friends.tab = tab;
							self.friends.query.clear();
						}
					}
				});
			});
		ui.separator();
		if matches!(self.friends.tab, Tab::Online | Tab::All)
			&& state.gateway_connected
			&& state.startup_warnings.presence
			&& self.friends.presence_warning_dismissed != Some(state.generation)
		{
			egui::Frame::new()
				.inner_margin(egui::Margin::symmetric(24, 8))
				.show(ui, |ui| {
					ui.horizontal_top(|ui| {
						icons::inline(ui, Icon::ShieldWarning, 18.0, colors.warning);
						ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
							if icons::button(
								ui,
								Icon::Close,
								22.0,
								&language.text("friends-dismiss-warning"),
							)
							.clicked()
							{
								self.friends.presence_warning_dismissed = Some(state.generation);
							}
							ui.with_layout(egui::Layout::left_to_right(egui::Align::TOP), |ui| {
								ui.add(
									egui::Label::new(language.text("friends-status-warning"))
										.wrap(),
								);
							});
						});
					});
				});
		}
		if self.friends.tab == Tab::Add {
			self.add_friend_page(ui, state, commands);
			return;
		}
		if self.friends.tab == Tab::Pending {
			self.friend_requests_page(ui, state, commands);
			return;
		}
		let voice_users = profiles::voice_users(state);
		let mut selected = None;
		let full = ui.available_rect_before_wrap();
		let show_active =
			matches!(self.friends.tab, Tab::Online | Tab::All) && full.width() >= 760.0;
		let panel_width = 344.0;
		let list_width = if show_active {
			(full.width() - panel_width).max(320.0)
		} else {
			full.width()
		};
		let mut list_ui = ui.new_child(
			egui::UiBuilder::new()
				.max_rect(egui::Rect::from_min_size(
					full.min,
					egui::vec2(list_width, full.height()),
				))
				.layout(egui::Layout::top_down(egui::Align::Min)),
		);
		egui::Frame::new()
			.inner_margin(egui::Margin::symmetric(24, 16))
			.show(&mut list_ui, |ui| {
				let search = search(
					ui,
					&mut self.friends.query,
					egui::Id::unique("friends-search"),
					&language.text("friends-search"),
				);
				#[cfg(feature = "demo")]
				if std::mem::take(&mut self.friends.focus_search) {
					search.request_focus();
				}
				#[cfg(not(feature = "demo"))]
				let _ = search;
				ui.add_space(20.0);
				self.friends.sync_list(state);
				section_label(
					ui,
					design::eyebrow(
						ui,
						format!(
							"{} \u{2014} {}",
							match self.friends.tab {
								Tab::All => language.text("friends-all-heading"),
								Tab::Restricted => language.text("friends-blocked-heading"),
								_ => language.text("friends-online"),
							},
							self.friends.list.len()
						),
						colors.muted,
					),
				);
				ui.add_space(8.0);
				ui.spacing_mut().item_spacing.y = 0.0;
				if self.friends.list.is_empty() {
					let searching = !self.friends.query.trim().is_empty();
					let title =
						if self.friends.tab == Tab::Restricted && !state.restricted_users_known() {
							language.text("friends-blocked-unavailable")
						} else if self.friends.tab != Tab::Restricted && !state.friends_known() {
							language.text("friends-unavailable")
						} else if searching {
							language.text(if self.friends.tab == Tab::Restricted {
								"friends-no-blocked-search"
							} else {
								"friends-no-search"
							})
						} else if self.friends.tab == Tab::Restricted {
							language.text("friends-no-blocked")
						} else if self.friends.tab == Tab::All {
							language.text("friends-none-yet")
						} else {
							language.text("friends-none-online")
						};
					let detail = if searching {
						language.text("friends-try-different")
					} else if self.friends.tab == Tab::Restricted {
						language.text("friends-blocked-help")
					} else {
						language.text("friends-add-help")
					};
					design::empty_state(
						ui,
						if self.friends.tab == Tab::Restricted {
							Icon::ShieldWarning
						} else {
							Icon::People
						},
						&title,
						&detail,
					);
					return;
				}
				let mut after_hot = false;
				self.scroll
					.attach(
						ui,
						if self.friends.tab == Tab::Restricted {
							"restricted-users"
						} else {
							"friends-list"
						},
						egui::ScrollArea::vertical().auto_shrink([false, false]),
					)
					.show_rows(ui, ROW, self.friends.list.len(), |ui, range| {
						for index in range {
							let restricted = (self.friends.tab == Tab::Restricted)
								.then(|| state.restricted_user(self.friends.list[index]))
								.flatten();
							let user = restricted
								.map(|(user, _, _)| user)
								.or_else(|| state.friend(self.friends.list[index]));
							let Some(user) = user else {
								continue;
							};
							ui.push_id(user.id.0, |ui| {
								let (status, custom, activities, clients) = if restricted.is_some()
								{
									(None, None, &[][..], model::ClientPlatforms::default())
								} else {
									let (status, custom, activities, clients) =
										profiles::presence(state, user.id, None);
									(
										profiles::shown_status(state, user.id, status),
										custom,
										activities,
										clients,
									)
								};
								let dm = restricted
									.is_none()
									.then(|| {
										state.channels.iter().find(|c| {
											c.guild.is_none()
												&& c.kind == 1 && c
												.recipients
												.iter()
												.any(|u| u.id == user.id)
										})
									})
									.flatten();
								let can_message = restricted.is_none()
									&& (dm.is_some()
										|| (!state.user_action_pending()
											&& (state.demo
												|| (state.gateway_connected
													&& state.auth == client_core::auth::AuthState::Authenticated))));
								let (rect, response, hot) =
									person_row(ui, after_hot, egui::Sense::click());
								after_hot = hot;
								let response = if can_message {
									response.on_hover_cursor(egui::CursorIcon::PointingHand)
								} else {
									response
								};
								response.widget_info(|| {
									egui::WidgetInfo::labeled(
										egui::Role::Button,
										can_message,
										&user.name,
									)
								});
								if can_message && response.clicked() {
									selected = Some(user.id);
								}
								user_menu::show(
									&response,
									state,
									user,
									user_menu::Place::Nowhere,
									&mut self.profile,
									&mut self.user_action,
								);
								let layout =
									RowLayout::new(rect, if restricted.is_none() { 2 } else { 1 });
								let avatar = self.avatars.show_plain(
									&mut ui
										.new_child(egui::UiBuilder::new().max_rect(layout.avatar)),
									user,
									40.0,
									state.demo,
								);
								if let Some(status) = status {
									profiles::presence_badge(
										ui,
										avatar.rect,
										status,
										clients,
										if hot { colors.hover } else { colors.chat },
									);
								} else if restricted.is_none() {
									profiles::presence_badge(
										ui,
										avatar.rect,
										"offline",
										clients,
										if hot { colors.hover } else { colors.chat },
									);
								}
								let mut text = ui.new_child(
									egui::UiBuilder::new()
										.max_rect(layout.text)
										.layout(egui::Layout::top_down(egui::Align::Min)),
								);
								text.spacing_mut().item_spacing.y = 1.0;
								text.spacing_mut().interact_size.y = 0.0;
								text.horizontal(|ui| {
									ui.spacing_mut().item_spacing.x = 6.0;
									ui.add(
										egui::Label::new(
											design::semibold(
												ui,
												state.user_display_name(user),
												15.0,
											)
											.color(colors.text_strong),
										)
										.truncate()
										.selectable(false),
									);
									let username = restricted
										.map(|(_, name, _)| name.as_str())
										.or_else(|| state.friend_username(user.id));
									if hot && let Some(username) = username {
										ui.add(
											egui::Label::new(
												RichText::new(username)
													.size(13.0)
													.color(colors.muted),
											)
											.truncate()
											.selectable(false),
										);
									}
								});
								let subtitle = restricted
									.map(|(_, _, ignored)| {
										language.text(if *ignored {
											"friends-ignored"
										} else {
											"friends-blocked"
										})
									})
									.or_else(|| profiles::subtitle(custom, activities))
									.unwrap_or_else(|| {
										status.map_or_else(
											|| language.text("status-offline"),
											|status| profiles::presence_label(status).to_owned(),
										)
									});
								let offline = restricted.is_none()
									&& status.is_none_or(|status| status == "offline");
								let subtitle_color = if offline {
									colors.muted.gamma_multiply(0.8)
								} else {
									colors.muted
								};
								text.horizontal(|ui| {
									ui.spacing_mut().item_spacing.x = 4.0;
									profiles::voice_badge(
										ui,
										restricted.is_none() && voice_users.contains(&user.id),
										true,
									);
									if let Some(activity) = activities.first() {
										icons::inline(
											ui,
											if activity.kind == 2 {
												Icon::Spotify
											} else {
												Icon::GameController
											},
											14.0,
											colors.positive,
										);
									}
									ui.add(
										egui::Label::new(
											RichText::new(&subtitle)
												.size(13.0)
												.color(subtitle_color),
										)
										.truncate()
										.selectable(false),
									)
									.on_hover_text(&subtitle);
								});
								let mut actions = ui.new_child(
									egui::UiBuilder::new()
										.max_rect(layout.actions)
										.layout(egui::Layout::left_to_right(egui::Align::Center)),
								);
								actions.spacing_mut().item_spacing.x = ACTION_GAP;
								if restricted.is_none() {
									let message = actions
										.add_enabled_ui(can_message, |ui| {
											round_action(
												ui,
												Icon::Threads,
												&language.text("friends-message"),
												colors.text_strong,
											)
										})
										.inner;
									if message.clicked() {
										selected = Some(user.id);
									}
								}
								let more = round_action(
									&mut actions,
									Icon::More,
									&language.text("friends-more"),
									colors.text_strong,
								);
								egui::Popup::menu(&more).show(|ui| {
									user_menu::contents(
										ui,
										state,
										user,
										user_menu::Place::Nowhere,
										&mut self.profile,
										&mut self.user_action,
										None,
									)
								});
							});
						}
					});
			});
		if show_active {
			let panel_rect = egui::Rect::from_min_size(
				egui::pos2(full.right() - panel_width, full.top()),
				egui::vec2(panel_width, full.height()),
			);
			ui.painter().rect_filled(
				panel_rect,
				0,
				design::section_surface(ui, colors.sidebar, design::ImageSection::MemberList),
			);
			ui.painter().vline(
				panel_rect.left(),
				panel_rect.y_range(),
				egui::Stroke::new(1.0, colors.border),
			);
			let mut panel_ui = ui.new_child(
				egui::UiBuilder::new()
					.max_rect(panel_rect.shrink(8.0))
					.layout(egui::Layout::top_down(egui::Align::Min)),
			);
			egui::ScrollArea::vertical()
				.auto_shrink([false, false])
				.show(&mut panel_ui, |ui| {
					self.active_now_panel(ui, state, commands);
				});
		}
		if let Some(user) = selected
			&& let Some(command) = state.open_friend_dm(user)
		{
			commands.push(command);
		}
	}
}

/// List heading aligned with the row content inset.
fn section_label(ui: &mut egui::Ui, text: RichText) {
	ui.horizontal(|ui| {
		ui.spacing_mut().interact_size.y = 0.0;
		ui.add_space(10.0);
		ui.label(text);
	});
}

/// Row height shared by the friend, request and restricted lists.
const ROW: f32 = 62.0;
const ACTION: f32 = 36.0;
const ACTION_GAP: f32 = 10.0;

/// Avatar, text and right-aligned action slots inside one person row.
struct RowLayout {
	avatar: egui::Rect,
	text: egui::Rect,
	actions: egui::Rect,
}
impl RowLayout {
	fn new(rect: egui::Rect, actions: usize) -> Self {
		let inner = rect.shrink2(vec2(10.0, 0.0));
		let width = actions as f32 * ACTION + actions.saturating_sub(1) as f32 * ACTION_GAP;
		let actions = egui::Rect::from_min_max(
			egui::pos2(inner.right() - width, rect.center().y - ACTION / 2.0),
			egui::pos2(inner.right(), rect.center().y + ACTION / 2.0),
		);
		Self {
			avatar: egui::Rect::from_min_size(
				egui::pos2(inner.left(), rect.center().y - 20.0),
				vec2(40.0, 40.0),
			),
			text: egui::Rect::from_min_max(
				egui::pos2(inner.left() + 52.0, rect.center().y - 19.0),
				egui::pos2(
					(actions.left() - 12.0).max(inner.left() + 53.0),
					rect.center().y + 21.0,
				),
			),
			actions,
		}
	}
}

/// Full-width person row with a rounded hover fill and inset dividers that step aside for
/// the hovered row. Returns whether the row is hot so the next row can hide its divider.
fn person_row(
	ui: &mut egui::Ui,
	after_hot: bool,
	sense: egui::Sense,
) -> (egui::Rect, egui::Response, bool) {
	let colors = design::palette(ui);
	let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), sense);
	let hot = response.contains_pointer() || response.has_focus();
	if hot {
		ui.painter()
			.rect_filled(rect, 8, design::row_highlight(ui, colors.hover, 1.0));
	} else if !after_hot {
		ui.painter().hline(
			egui::Rangef::new(rect.left() + 10.0, rect.right() - 10.0),
			rect.top(),
			egui::Stroke::new(1.0, colors.border),
		);
	}
	(rect, response, hot)
}

/// Round row action; `tint` colours the glyph while hovered.
fn round_action(ui: &mut egui::Ui, icon: Icon, label: &str, tint: Color32) -> egui::Response {
	let colors = design::palette(ui);
	let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(ACTION), egui::Sense::click());
	let enabled = ui.is_enabled();
	let hot = enabled && (response.hovered() || response.has_focus());
	let painter = ui.painter();
	painter.circle_filled(
		rect.center(),
		ACTION / 2.0,
		if hot {
			design::mix(colors.base, colors.text, 0.08)
		} else {
			colors.base
		},
	);
	if response.has_focus() {
		painter.circle_stroke(
			rect.center(),
			ACTION / 2.0 + 1.0,
			egui::Stroke::new(2.0, colors.accent),
		);
	}
	icons::paint(
		painter,
		icon,
		egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(18.0)),
		if !enabled {
			colors.muted.gamma_multiply(0.5)
		} else if hot {
			tint
		} else {
			colors.text
		},
	);
	response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
	response.on_hover_text(label)
}

/// Pill tab in the friends header; `accent` is the filled Add Friend call to action.
pub(super) fn header_tab(
	ui: &mut egui::Ui,
	title: &str,
	count: Option<usize>,
	selected: bool,
	accent: bool,
) -> egui::Response {
	let colors = design::palette(ui);
	let font = egui::FontId::new(
		14.0,
		if accent && !selected {
			design::ink_family(
				ui,
				design::Weight::Medium,
				colors.accent_text,
				colors.accent,
			)
		} else {
			design::medium_family(ui.ctx())
		},
	);
	let galley = ui
		.painter()
		.layout_no_wrap(title.to_owned(), font, Color32::WHITE);
	let badge = count.map(|count| {
		ui.painter().layout_no_wrap(
			count.min(99).to_string(),
			egui::FontId::new(11.0, design::semibold_family(ui.ctx())),
			Color32::WHITE,
		)
	});
	let badge_width = badge.as_ref().map_or(0.0, |b| b.size().x.max(8.0) + 14.0);
	let (rect, response) = ui.allocate_exact_size(
		vec2(galley.size().x + 20.0 + badge_width, 30.0),
		egui::Sense::click(),
	);
	let hot = response.hovered() || response.has_focus();
	let (fill, text) = if accent && selected {
		(colors.accent.gamma_multiply(0.18), colors.accent)
	} else if accent {
		(
			if hot {
				colors.accent.linear_multiply(1.1)
			} else {
				colors.accent
			},
			colors.accent_text,
		)
	} else if selected {
		(colors.selected, colors.text_strong)
	} else if hot {
		(colors.hover, colors.text)
	} else {
		(Color32::TRANSPARENT, colors.muted)
	};
	let painter = ui.painter();
	painter.rect_filled(rect, 6, fill);
	if response.has_focus() {
		painter.rect_stroke(
			rect.expand(1.0),
			7,
			egui::Stroke::new(2.0, colors.accent),
			egui::StrokeKind::Outside,
		);
	}
	let left = rect.left() + 10.0;
	painter.galley_with_override_text_color(
		egui::pos2(left, rect.center().y - galley.size().y / 2.0),
		galley.clone(),
		text,
	);
	if let Some(badge) = badge {
		let pill = egui::Rect::from_center_size(
			egui::pos2(
				left + galley.size().x + 6.0 + badge_width / 2.0 - 3.0,
				rect.center().y,
			),
			vec2(badge.size().x.max(8.0) + 8.0, 16.0),
		);
		painter.rect_filled(pill, 8, colors.badge_fill());
		painter.galley_with_override_text_color(
			pill.center() - badge.size() / 2.0,
			badge,
			Color32::WHITE,
		);
	}
	response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, selected, title));
	response
}

/// Rounded search field with a trailing search glyph that becomes a clear button.
fn search(ui: &mut egui::Ui, query: &mut String, id: egui::Id, hint: &str) -> egui::Response {
	let colors = design::palette(ui);
	let frame = egui::Frame::new()
		.fill(colors.base)
		.corner_radius(8)
		.inner_margin(egui::Margin::symmetric(12, 6))
		.show(ui, |ui| {
			ui.horizontal(|ui| {
				let edit = ui.add(
					egui::TextEdit::singleline(query)
						.align(egui::Align2::LEFT_CENTER)
						.id(id)
						.hint_text(hint)
						.char_limit(128)
						.frame(egui::Frame::NONE)
						.desired_width((ui.available_width() - 30.0).max(40.0)),
				);
				ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
					if query.is_empty() {
						icons::inline(ui, Icon::Search, 18.0, colors.muted);
					} else if icons::button(
						ui,
						Icon::Close,
						22.0,
						&crate::i18n::translate("friends-search-clear-search"),
					)
					.clicked()
					{
						query.clear();
					}
				});
				edit
			})
			.inner
		});
	let edit = frame.inner;
	ui.painter().rect_stroke(
		frame.response.rect,
		8,
		if edit.has_focus() {
			egui::Stroke::new(2.0, colors.accent)
		} else {
			egui::Stroke::new(1.0, colors.border)
		},
		egui::StrokeKind::Inside,
	);
	edit
}

#[cfg(test)]
mod tests {
	use super::*;
	use client_core::{Envelope, Event, user_actions::Event as Relationship};
	use model::{Id, Patch};

	fn apply(state: &mut State, event: Event) {
		state.apply(Envelope {
			generation: state.generation,
			event,
		});
	}

	// Keep the pre-cache selection algorithm as a behavioral oracle.
	fn uncached(friends: &Friends, state: &State) -> Vec<Id> {
		let query = friends.query.trim().to_lowercase();
		let filter = |user: &&model::User| {
			let (status, _, _, _) = profiles::presence(state, user.id, None);
			(friends.tab != Tab::Online || matches!(status, Some("online" | "idle" | "dnd")))
				&& (user.name.to_lowercase().contains(&query)
					|| state
						.user_display_name(user)
						.to_lowercase()
						.contains(&query)
					|| if friends.tab == Tab::Restricted {
						state
							.restricted_user(user.id)
							.map(|(_, name, _)| name.as_str())
					} else {
						state.friend_username(user.id)
					}
					.is_some_and(|name| name.to_lowercase().contains(&query)))
		};
		let mut rows: Vec<_> = if friends.tab == Tab::Restricted {
			state
				.restricted_users()
				.map(|(user, _, _)| user)
				.filter(filter)
				.collect()
		} else {
			state.friends().filter(filter).collect()
		};
		rows.sort_unstable_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
		rows.into_iter().map(|user| user.id).collect()
	}

	fn check_cache(friends: &mut Friends, state: &State) {
		friends.sync_list(state);
		assert_eq!(&*friends.list, uncached(friends, state));
		assert!(
			!friends.sync_list(state),
			"unchanged paint rebuilt the list"
		);
	}

	#[test]
	fn friends_cache_matches_uncached_across_relationship_and_session_changes() {
		let mut state = test_support::friends_demo_state();
		let mut friends = Friends::default();
		check_cache(&mut friends, &state);
		for _ in 0..100 {
			assert!(!friends.sync_list(&state));
		}
		for event in [Event::Disconnected, Event::Resumed] {
			apply(&mut state, event);
			assert!(friends.sync_list(&state));
			check_cache(&mut friends, &state);
		}
		for tab in [Tab::All, Tab::Online, Tab::Restricted] {
			friends.tab = tab;
			for query in ["", "robin.synthetic", " CASEY ", "no-match"] {
				friends.query = query.into();
				check_cache(&mut friends, &state);
			}
		}
		friends.tab = Tab::All;
		friends.query = "renamed".into();
		check_cache(&mut friends, &state);
		let mut user = state.friend(Id(1001)).unwrap().clone();
		user.name = "Renamed".into();
		for event in [
			Relationship::FriendProfile((user.clone(), "new.username".into())),
			Relationship::Nickname {
				user: user.id,
				text: "Other name".into(),
			},
			Relationship::Nicknames(vec![(user.id, "Renamed nickname".into())]),
			Relationship::Relationship {
				user: user.id,
				blocked: true,
			},
			Relationship::Relationship {
				user: user.id,
				blocked: false,
			},
			Relationship::Friend {
				user: user.id,
				friend: true,
				profile: Some((user.clone(), "new.username".into())),
			},
			Relationship::Friend {
				user: user.id,
				friend: false,
				profile: None,
			},
			Relationship::Friends(Some(vec![(user, "new.username".into())])),
			Relationship::Relationships(None),
			Relationship::Relationships(Some(vec![(Id(1001), false)])),
			Relationship::Friends(None),
		] {
			apply(&mut state, Event::UserAction(event));
			check_cache(&mut friends, &state);
		}
		state.logout();
		check_cache(&mut friends, &state);
		assert!(friends.list.is_empty());

		{
			let mut state = test_support::friends_demo_state();
			let mut friends = Friends::default();
			check_cache(&mut friends, &state);
			for status in [
				Patch::Absent,
				Patch::Value("idle".into()),
				Patch::Value("dnd".into()),
			] {
				apply(
					&mut state,
					Event::DirectPresence(vec![client_core::presence::Update {
						user: Id(1001),
						avatar: Patch::Absent,
						status,
						custom_status: Patch::Null,
						activities: Patch::Value(vec![model::RichActivity {
							kind: 0,
							name: "Synthetic game".into(),
							details: None,
							state: None,
							image: None,
							small_image: None,
							ends_at: None,
							started_at: None,
						}]),
						clients: Patch::Absent,
					}]),
				);
				assert!(!friends.sync_list(&state));
				let (_, custom, activities, _) = profiles::presence(&state, Id(1001), None);
				assert_eq!(
					profiles::subtitle(custom, activities).as_deref(),
					Some("Playing Synthetic game")
				);
				check_cache(&mut friends, &state);
			}
			for status in [
				Patch::Null,
				Patch::Value("online".into()),
				Patch::Value("offline".into()),
			] {
				apply(
					&mut state,
					Event::DirectPresence(vec![client_core::presence::Update {
						user: Id(1001),
						avatar: Patch::Absent,
						status,
						custom_status: Patch::Absent,
						activities: Patch::Absent,
						clients: Patch::Absent,
					}]),
				);
				assert!(friends.sync_list(&state));
				check_cache(&mut friends, &state);
			}
			friends.tab = Tab::All;
			check_cache(&mut friends, &state);
			apply(&mut state, Event::Disconnected);
			assert!(!friends.sync_list(&state));
			apply(&mut state, Event::Resumed);
			assert!(!friends.sync_list(&state));
			state.apply(Envelope {
				generation: state.generation + 1,
				event: Event::UserAction(Relationship::Friends(None)),
			});
			assert!(!friends.sync_list(&state));
			apply(&mut state, Event::Resync);
			check_cache(&mut friends, &state);
		}
	}

	#[test]
	fn friends_cache_replaces_ready_rows_and_rolls_back_optimistic_blocks() {
		for tab in [Tab::Online, Tab::All] {
			let mut state = test_support::friends_demo_state();
			let mut friends = Friends {
				tab,
				..Default::default()
			};
			check_cache(&mut friends, &state);
			let previous = friends.list.clone();
			let replacement: Vec<_> = state
				.friends()
				.map(|user| {
					let mut replacement = user.clone();
					replacement.id = Id(user.id.0 + 10_000);
					(
						replacement,
						state.friend_username(user.id).unwrap().to_owned(),
					)
				})
				.collect();
			let target = replacement[0].0.id;
			let presence = replacement
				.iter()
				.enumerate()
				.map(|(index, (user, _))| client_core::presence::Update {
					user: user.id,
					avatar: Patch::Absent,
					status: Patch::Value(if index < 7 { "online" } else { "offline" }.into()),
					custom_status: Patch::Null,
					activities: Patch::Null,
					clients: Patch::Absent,
				})
				.collect();
			let owner = state.user.clone().unwrap();
			let generation = state.generation;
			apply(
				&mut state,
				Event::Ready {
					permissions: Default::default(),
					user: owner,
					guilds: vec![],
					channels: vec![],
				},
			);
			apply(
				&mut state,
				Event::UserAction(Relationship::Relationships(Some(vec![]))),
			);
			apply(
				&mut state,
				Event::UserAction(Relationship::Friends(Some(replacement))),
			);
			apply(&mut state, Event::DirectPresence(presence));
			// Keep the old UI cache through READY and repopulation: equal row counts are not a key.
			assert_eq!(state.generation, generation);
			assert!(friends.sync_list(&state));
			assert_eq!(friends.list.len(), previous.len());
			assert!(friends.list.iter().all(|id| !previous.contains(id)));
			check_cache(&mut friends, &state);
			let restored = friends.list.clone();
			let revision = state.revision;
			let command = state.set_user_blocked(target, true).unwrap();
			assert_eq!(state.revision, revision);
			assert!(friends.sync_list(&state));
			assert_eq!(friends.list.len() + 1, restored.len());
			assert!(!friends.list.contains(&target));
			check_cache(&mut friends, &state);
			state.command_rejected(command);
			assert_eq!(state.revision, revision);
			assert!(friends.sync_list(&state));
			assert_eq!(friends.list, restored);
			check_cache(&mut friends, &state);
		}
	}
}
