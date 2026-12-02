//! Small Annex-B H.264 packetizer for a single Go Live video stream.
use std::{collections::VecDeque, time::Duration};
use tokio::time::Instant;

const MTU: usize = 1200;
const RTP_HEADER: usize = 12;
// XChaCha20-Poly1305 tag plus the rtpsize nonce trailer.
const TRANSPORT_OVERHEAD: usize = 20;
// Reserve the original sequence number added by RFC 4588 retransmission.
const MAX_PAYLOAD: usize = MTU - RTP_HEADER - TRANSPORT_OVERHEAD - 2;
pub(crate) const MAX_FRAGMENTS: usize = 2048;
const MAX_DAVE_FRAME: usize = 2 * 1024 * 1024 + 64 * 1024;

pub(crate) struct Packet {
	pub header: [u8; RTP_HEADER],
	pub payload: Vec<u8>,
}

/// libwebrtc's default: the pacer drains at 2.5x the encoder target, so an average frame
/// leaves in well under its frame interval while keyframes still avoid a line-rate burst.
const PACING_FACTOR: f64 = 2.5;
/// Longest sleep the pacer accounts for. A coarse OS timer (Windows' 15.6 ms default tick)
/// or a delayed task sends proportionally more on its next wake instead of losing frames.
const MAX_CATCH_UP: Duration = Duration::from_millis(100);
/// Budget a fresh access unit may send before the first pacing sleep.
const INITIAL_BURST: f64 = (4 * MTU) as f64;

/// One bounded access unit, paced by elapsed time against the encoder target.
pub(crate) struct Pacer {
	packets: std::vec::IntoIter<Packet>,
	credit: f64,
	repair_credit: f64,
	updated: Instant,
	progress: Instant,
	pub deadline: Instant,
}
impl Pacer {
	pub fn new() -> Self {
		Self {
			packets: Vec::new().into_iter(),
			credit: INITIAL_BURST,
			repair_credit: 0.0,
			updated: Instant::now(),
			progress: Instant::now(),
			deadline: Instant::now(),
		}
	}
	pub fn is_empty(&self) -> bool {
		self.packets.len() == 0
	}
	pub fn clear(&mut self) {
		self.packets = Vec::new().into_iter();
	}
	pub fn stale(&self, now: Instant) -> bool {
		!self.is_empty() && now.duration_since(self.progress) >= Duration::from_millis(500)
	}
	pub fn queue(&mut self, packets: Vec<Packet>, now: Instant) {
		// Idle time is not banked into a burst; only the small initial allowance carries over.
		self.credit = self.credit.min(INITIAL_BURST);
		self.updated = now;
		self.packets = packets.into_iter();
		self.deadline = now;
		self.progress = now;
	}
	fn refill(&mut self, now: Instant, bitrate: u32) {
		let elapsed = now
			.saturating_duration_since(self.updated)
			.min(MAX_CATCH_UP)
			.as_secs_f64();
		self.updated = now;
		let target = f64::from(bitrate) / 8.0;
		let added = elapsed * target * PACING_FACTOR;
		// Keep a 5 ms bucket on precise timers; a longer wake may spend what it accrued.
		let limit = (target * PACING_FACTOR * 0.005)
			.max(INITIAL_BURST)
			.max(added);
		self.credit = (self.credit + added).min(limit);
		self.repair_credit = (self.repair_credit + elapsed * target * 0.20).min((2 * MTU) as f64);
	}
	pub fn allow_repair(&mut self, now: Instant, bitrate: u32) -> bool {
		self.refill(now, bitrate);
		if self.credit < MTU as f64 || self.repair_credit < MTU as f64 {
			return false;
		}
		self.credit -= MTU as f64;
		self.repair_credit -= MTU as f64;
		true
	}
	pub fn next_batch(&mut self, now: Instant, bitrate: u32) -> impl Iterator<Item = Packet> + '_ {
		self.refill(now, bitrate);
		let mut count = 0;
		let mut shortfall = 0.0;
		for packet in self.packets.as_slice() {
			let bytes = (RTP_HEADER + packet.payload.len() + TRANSPORT_OVERHEAD) as f64;
			if bytes > self.credit {
				shortfall = bytes - self.credit;
				break;
			}
			self.credit -= bytes;
			count += 1;
		}
		// Sleep until the next media packet, or else a pending repair, is affordable.
		let target = f64::from(bitrate.max(1)) / 8.0;
		let wait = if count < self.packets.len() {
			shortfall / (target * PACING_FACTOR)
		} else {
			((MTU as f64 - self.repair_credit) / (target * 0.20))
				.max((MTU as f64 - self.credit) / (target * PACING_FACTOR))
				.max(0.0)
		};
		self.deadline = now + Duration::from_secs_f64(wait.min(0.1)).max(Duration::from_millis(1));
		// A large IDR at a reduced bitrate needs time to drain. Only a lack of
		// progress expires it, otherwise every replacement IDR could be cut off too.
		if count > 0 {
			self.progress = now;
		}
		self.packets.by_ref().take(count)
	}
}

const MIN_BIT_RATE: u32 = 500_000;
const START_BIT_RATE: u32 = 2_500_000;
const LOSS_BACKOFF: u8 = 26; // 10% of packets, or 10% of one second's expected packets.
const LOSS_GROW: u8 = 5; // 2%
const RTT_LOW_WINDOW: Duration = Duration::from_secs(60);
const RTT_GROW_MARGIN: Duration = Duration::from_millis(25);
const RTT_BACKOFF_MARGIN: Duration = Duration::from_millis(60);
const HOLD_AFTER_CONGESTION: Duration = Duration::from_secs(3);

/// Delay- and loss-aware send control. Starts below the selected quality so a share never
/// floods the uplink while the first reports are in flight, then grows only while the path
/// stays close to its recent best round-trip time.
pub(crate) struct Rate {
	pub target: u32,
	maximum: u32,
	at: Instant,
	last_congestion: Instant,
	loss: Option<u8>,
	limit: Option<(u32, Instant)>,
	estimate: Option<u32>,
	rtt: Option<Duration>,
	lowest_rtt: Option<(Duration, Instant)>,
	rtt_strikes: u8,
	last_loss: Option<u8>,
	last_rtt: Option<Duration>,
}
impl Rate {
	pub fn new(maximum: u32, now: Instant) -> Self {
		let floor = MIN_BIT_RATE.min(maximum);
		Self {
			target: START_BIT_RATE.clamp(floor, maximum.max(floor)),
			maximum,
			at: now,
			last_congestion: now,
			loss: None,
			limit: None,
			estimate: None,
			rtt: None,
			lowest_rtt: None,
			rtt_strikes: 0,
			last_loss: None,
			last_rtt: None,
		}
	}

	pub fn last_feedback(&self) -> (Option<u8>, Option<Duration>) {
		(self.last_loss, self.last_rtt)
	}
	pub fn observe(
		&mut self,
		loss: Option<u8>,
		estimate: Option<u32>,
		rtt: Option<Duration>,
		now: Instant,
	) {
		if let Some(loss) = loss {
			self.last_loss = Some(loss);
			self.loss = Some(self.loss.map_or(loss, |old| old.max(loss)));
		}
		if let Some(estimate) = estimate {
			self.estimate = Some(self.estimate.map_or(estimate, |old| old.min(estimate)));
		}
		if let Some(rtt) = rtt.filter(|rtt| *rtt < Duration::from_secs(10)) {
			self.last_rtt = Some(rtt);
			self.rtt = Some(rtt);
			match self.lowest_rtt {
				Some((low, at)) if now.duration_since(at) < RTT_LOW_WINDOW => {
					if rtt < low {
						self.lowest_rtt = Some((rtt, now));
					}
				}
				_ => self.lowest_rtt = Some((rtt, now)),
			}
		}
	}
	pub fn tick(&mut self, now: Instant) -> Option<u32> {
		if now.duration_since(self.at) < Duration::from_secs(1) {
			return None;
		}
		self.at = now;
		let loss = self.loss.take();
		let estimate = self.estimate.take();
		let rtt = self.rtt.take();
		if let Some(estimate) = estimate {
			// REMB describes the wire rate; leave room for RTP/AEAD and bounded repairs.
			self.limit = Some((estimate.saturating_mul(4) / 5, now));
		}
		let floor = MIN_BIT_RATE.min(self.maximum);
		let ceiling = self
			.limit
			.filter(|(_, at)| now.duration_since(*at) < Duration::from_secs(5))
			.map_or(self.maximum, |(limit, _)| limit.min(self.maximum))
			.max(floor);
		let lowest = self.lowest_rtt.map(|(rtt, _)| rtt);
		if rtt.is_some_and(|rtt| {
			lowest.is_some_and(|lowest| rtt > lowest.saturating_add(RTT_BACKOFF_MARGIN))
		}) {
			self.rtt_strikes = self.rtt_strikes.saturating_add(1);
		} else if rtt.is_some() {
			self.rtt_strikes = 0;
		}
		let loss_cut = loss.is_some_and(|loss| loss >= LOSS_BACKOFF);
		let rtt_cut = self.rtt_strikes >= 2;
		let evidence = loss.is_some() || estimate.is_some() || rtt.is_some();
		let mut target = self.target.min(ceiling);
		if loss_cut || rtt_cut {
			target = target.saturating_mul(85) / 100;
			self.last_congestion = now;
			self.rtt_strikes = 0;
		} else if target < self.target {
			// REMB lowered the ceiling even though no report called this loss.
			self.last_congestion = now;
		} else if evidence
			&& now.duration_since(self.last_congestion) >= HOLD_AFTER_CONGESTION
			&& loss.is_none_or(|loss| loss <= LOSS_GROW)
			&& rtt.is_none_or(|rtt| {
				lowest.is_none_or(|lowest| rtt <= lowest.saturating_add(RTT_GROW_MARGIN))
			}) {
			target = target
				.saturating_add((target.saturating_mul(8) / 100).max(50_000))
				.min(ceiling);
		}
		target = target.clamp(floor, self.maximum);
		if target == self.target {
			return None;
		}
		self.target = target;
		Some(target)
	}
}

const HISTORY_PACKETS: usize = 2048;
const HISTORY_BYTES: usize = 2 * 1024 * 1024;
const HISTORY_AGE: Duration = Duration::from_secs(1);
struct Sent {
	packet: Packet,
	at: Instant,
	retries: u8,
	last_retry: Option<Instant>,
}
impl Sent {
	fn bytes(&self) -> usize {
		std::mem::size_of::<Self>() + self.packet.payload.capacity()
	}
}

/// One media sender's counters and the once-a-second RTCP sender report. Receivers echo
/// the report's timestamp in their next report, which is the only way to measure RTT for
/// congestion control without WebRTC's transport-wide feedback.
pub(crate) struct SenderReport {
	packets: u64,
	octets: u64,
	timestamp: u32,
	next: Instant,
}
impl SenderReport {
	pub fn new(now: Instant) -> Self {
		Self {
			packets: 0,
			octets: 0,
			timestamp: 0,
			next: now + Duration::from_secs(1),
		}
	}
	pub fn sent(&mut self, packet: &Packet) {
		self.packets = self.packets.saturating_add(1);
		self.octets = self.octets.saturating_add(packet.payload.len() as u64);
		self.timestamp = u32::from_be_bytes([
			packet.header[4],
			packet.header[5],
			packet.header[6],
			packet.header[7],
		]);
	}
	pub fn build(&mut self, ssrc: u32, now: Instant) -> Option<([u8; 8], Vec<u8>)> {
		if now < self.next || ssrc == 0 {
			return None;
		}
		self.next = now + Duration::from_secs(1);
		let mut header = [0x80, 200, 0, 6, 0, 0, 0, 0];
		header[4..].copy_from_slice(&ssrc.to_be_bytes());
		let mut body = Vec::with_capacity(20);
		body.extend_from_slice(&ntp_now().to_be_bytes());
		body.extend_from_slice(&self.timestamp.to_be_bytes());
		body.extend_from_slice(&(self.packets as u32).to_be_bytes());
		body.extend_from_slice(&(self.octets as u32).to_be_bytes());
		Some((header, body))
	}
}

fn ntp_now() -> u64 {
	let Ok(now) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) else {
		return 0;
	};
	let seconds = now.as_secs().wrapping_add(2_208_988_800);
	let fraction = (u64::from(now.subsec_nanos()) << 32) / 1_000_000_000;
	(seconds << 32) | fraction
}

/// DAVE ciphertext only, cleared across every encryption transition.
#[derive(Default)]
pub(crate) struct History {
	packets: VecDeque<Sent>,
	bytes: usize,
	pending: VecDeque<u16>,
}
impl History {
	pub fn clear(&mut self) {
		self.packets.clear();
		self.pending.clear();
		self.bytes = 0;
	}
	pub fn expire(&mut self, now: Instant) {
		while self
			.packets
			.front()
			.is_some_and(|sent| now.duration_since(sent.at) >= HISTORY_AGE)
		{
			self.bytes -= self.packets.pop_front().unwrap().bytes();
		}
		if self.packets.is_empty() {
			self.pending.clear();
		}
	}
	pub fn remember(&mut self, packet: Packet, now: Instant) {
		self.expire(now);
		let sent = Sent {
			packet,
			at: now,
			retries: 0,
			last_retry: None,
		};
		let bytes = sent.bytes();
		if bytes > HISTORY_BYTES {
			return;
		}
		while self.packets.len() >= HISTORY_PACKETS || self.bytes + bytes > HISTORY_BYTES {
			self.bytes -= self.packets.pop_front().unwrap().bytes();
		}
		self.bytes += bytes;
		self.packets.push_back(sent);
	}
	/// A cache miss needs an IDR instead of resending media outside the repair window.
	pub fn request(&mut self, sequences: &[u16], now: Instant) -> bool {
		self.expire(now);
		let mut missing = false;
		for &seq in sequences.iter().take(128) {
			let Some(sent) = self
				.packets
				.iter()
				.find(|sent| sent.packet.header[2..4] == seq.to_be_bytes())
			else {
				missing = true;
				continue;
			};
			if sent.retries >= 2 {
				missing = true;
				continue;
			}
			if self.pending.len() < 128
				&& !self.pending.contains(&seq)
				&& sent
					.last_retry
					.is_none_or(|at| now.duration_since(at) >= Duration::from_millis(50))
			{
				self.pending.push_back(seq);
			}
		}
		missing
	}
	pub fn has_pending(&self) -> bool {
		!self.pending.is_empty()
	}
	pub fn repair(&mut self, ssrc: u32, sequence: &mut u16, now: Instant) -> Option<Packet> {
		self.expire(now);
		if ssrc == 0 {
			return None;
		}
		// Drain stale requests in this bounded pass, rather than charging an MTU
		// of repair budget for each one and blocking newer useful retransmissions.
		while let Some(seq) = self.pending.pop_front() {
			let Some(sent) = self
				.packets
				.iter_mut()
				.find(|sent| sent.packet.header[2..4] == seq.to_be_bytes())
			else {
				continue;
			};
			if sent.retries >= 2 {
				continue;
			}
			sent.retries += 1;
			sent.last_retry = Some(now);
			let mut header = sent.packet.header;
			header[1] = (header[1] & 0x80) | 102;
			header[2..4].copy_from_slice(&sequence.to_be_bytes());
			header[8..12].copy_from_slice(&ssrc.to_be_bytes());
			*sequence = sequence.wrapping_add(1);
			let mut payload = Vec::with_capacity(sent.packet.payload.len() + 2);
			payload.extend_from_slice(&seq.to_be_bytes());
			payload.extend_from_slice(&sent.packet.payload);
			return Some(Packet { header, payload });
		}
		None
	}
}

/// Packetize an already DAVE-encrypted Annex-B H.264 frame as RFC 6184 NAL/FU-A RTP.
pub(crate) fn packetize(
	frame: &[u8],
	sequence: &mut u16,
	timestamp: u32,
	ssrc: u32,
) -> Result<Vec<Packet>, &'static str> {
	if frame.len() > MAX_DAVE_FRAME {
		return Err("DAVE H264 frame exceeds the sharing limit");
	}
	let nalus = nalus(frame)?;
	let mut packets = Vec::new();
	for (index, nalu) in nalus.iter().enumerate() {
		if nalu.is_empty() {
			continue;
		}
		let last_nalu = index + 1 == nalus.len();
		if nalu.len() <= MAX_PAYLOAD {
			push(
				&mut packets,
				sequence,
				timestamp,
				ssrc,
				nalu.to_vec(),
				last_nalu,
			)?;
			continue;
		}
		if nalu.len() < 2 {
			return Err("Invalid H264 NAL unit");
		}
		let indicator = (nalu[0] & 0xe0) | 28;
		let kind = nalu[0] & 0x1f;
		let mut offset = 1;
		while offset < nalu.len() {
			let take = (nalu.len() - offset).min(MAX_PAYLOAD - 2);
			let mut payload = Vec::with_capacity(take + 2);
			payload.push(indicator);
			payload.push(
				kind | if offset == 1 { 0x80 } else { 0 }
					| if offset + take == nalu.len() { 0x40 } else { 0 },
			);
			payload.extend_from_slice(&nalu[offset..offset + take]);
			let last = last_nalu && offset + take == nalu.len();
			push(&mut packets, sequence, timestamp, ssrc, payload, last)?;
			offset += take;
		}
	}
	if packets.is_empty() {
		return Err("H264 frame has no NAL units");
	}
	Ok(packets)
}

pub(crate) fn validate_source(frame: &[u8]) -> Result<(), &'static str> {
	if frame.len() > 2 * 1024 * 1024 {
		return Err("H264 frame exceeds the sharing limit");
	}
	nalus(frame).map(|_| ())
}

fn push(
	packets: &mut Vec<Packet>,
	sequence: &mut u16,
	timestamp: u32,
	ssrc: u32,
	payload: Vec<u8>,
	marker: bool,
) -> Result<(), &'static str> {
	if packets.len() == MAX_FRAGMENTS {
		return Err("H264 frame exceeds fragment limit");
	}
	let mut header = [0; RTP_HEADER];
	header[0] = 0x80;
	header[1] = 101 | u8::from(marker) << 7;
	header[2..4].copy_from_slice(&sequence.to_be_bytes());
	header[4..8].copy_from_slice(&timestamp.to_be_bytes());
	header[8..12].copy_from_slice(&ssrc.to_be_bytes());
	*sequence = sequence.wrapping_add(1);
	packets.push(Packet { header, payload });
	Ok(())
}

fn nalus(frame: &[u8]) -> Result<Vec<&[u8]>, &'static str> {
	let mut starts = Vec::new();
	let mut at = 0;
	while at + 3 <= frame.len() {
		let size = if frame[at..].starts_with(&[0, 0, 0, 1]) {
			4
		} else if frame[at..].starts_with(&[0, 0, 1]) {
			3
		} else {
			at += 1;
			continue;
		};
		if starts.len() == MAX_FRAGMENTS {
			return Err("H264 frame exceeds fragment limit");
		}
		starts.push((at, size));
		at += size;
	}
	if starts.is_empty() || starts[0].0 != 0 {
		return Err("H264 frame is not Annex-B");
	}
	let mut out = Vec::with_capacity(starts.len());
	for (index, (start, size)) in starts.iter().enumerate() {
		let end = starts.get(index + 1).map_or(frame.len(), |next| next.0);
		if start + size >= end {
			return Err("H264 frame contains an empty NAL unit");
		}
		out.push(&frame[start + size..end]);
	}
	Ok(out)
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::{crypto::Dave, test_mls::Delivery};

	fn depacketize(packets: &[Packet]) -> Vec<u8> {
		let mut frame = Vec::new();
		let mut fragmented = false;
		for packet in packets {
			if packet.payload[0] & 0x1f == 28 {
				if packet.payload[1] & 0x80 != 0 {
					assert!(!fragmented);
					frame.extend([0, 0, 0, 1]);
					frame.push((packet.payload[0] & 0xe0) | (packet.payload[1] & 0x1f));
					fragmented = true;
				} else {
					assert!(fragmented);
				}
				frame.extend_from_slice(&packet.payload[2..]);
				if packet.payload[1] & 0x40 != 0 {
					fragmented = false;
				}
			} else {
				assert!(!fragmented);
				frame.extend([0, 0, 0, 1]);
				frame.extend_from_slice(&packet.payload);
			}
		}
		assert!(!fragmented);
		frame
	}
	#[test]
	fn fragments_annex_b_h264_with_a_final_marker() {
		assert!(validate_source(&[0, 0, 0, 1, 0x65, 1, 0, 0, 1]).is_err());
		let mut frame = vec![0, 0, 0, 1, 0x65];
		frame.resize(frame.len() + MAX_PAYLOAD * 2, 7);
		frame.extend([0, 0, 1, 0x41, 9]);
		let mut sequence = 7;
		let packets = packetize(&frame, &mut sequence, 90_000, 11).unwrap();
		assert!(packets.len() > 2 && packets.len() <= MAX_FRAGMENTS);
		assert!(
			packets[..packets.len() - 1]
				.iter()
				.all(|packet| packet.header[1] & 0x80 == 0)
		);
		assert_eq!(packets.last().unwrap().header[1], 101 | 0x80);
		assert!(
			packets
				.iter()
				.all(
					|packet| packet.header.len() + packet.payload.len() + TRANSPORT_OVERHEAD <= MTU
				)
		);
		assert_eq!(packets[0].payload[0] & 0x1f, 28);
		assert_ne!(packets[0].payload[1] & 0x80, 0);
		let mut rebuilt = Vec::new();
		for packet in packets
			.iter()
			.take_while(|packet| packet.payload[0] & 0x1f == 28)
		{
			if packet.payload[1] & 0x80 != 0 {
				rebuilt.push((packet.payload[0] & 0xe0) | (packet.payload[1] & 0x1f));
			}
			rebuilt.extend_from_slice(&packet.payload[2..]);
		}
		assert_eq!(rebuilt, frame[4..5 + MAX_PAYLOAD * 2]);
	}
	#[test]
	fn dave_h264_ciphertext_packetizes_without_extra_start_codes() {
		let server = Delivery::new();
		let mut alice = Dave::new(1, Some(2), 3).unwrap();
		let mut bob = Dave::new(2, Some(1), 3).unwrap();
		alice.session.set_external_sender(&server.external).unwrap();
		bob.session.set_external_sender(&server.external).unwrap();
		let (commit, welcome) = server.add(&mut alice, &bob.key_package().unwrap());
		let mut committed = vec![0, 5];
		committed.extend(commit);
		let mut welcomed = vec![0, 5];
		welcomed.extend(welcome);
		assert_eq!(alice.group_changed(29, &committed).unwrap(), 5);
		assert_eq!(bob.group_changed(30, &welcomed).unwrap(), 5);
		alice.execute(5).unwrap();
		bob.execute(5).unwrap();

		let mut original = vec![0, 0, 0, 1, 0x67, 0x64, 0, 0x1f, 0xac, 0xd9, 0x40];
		original.extend([0, 0, 0, 1, 0x65, 0x88]);
		original.resize(original.len() + MAX_PAYLOAD * 2, 7);
		let encrypted = alice
			.session
			.encrypt(davey::MediaType::VIDEO, davey::Codec::H264, &original)
			.unwrap()
			.into_owned();
		assert_eq!(nalus(&encrypted).unwrap().len(), 2);
		let mut sequence = 0;
		let packets = packetize(&encrypted, &mut sequence, 90_000, 11).unwrap();
		let restored = depacketize(&packets);
		assert_eq!(restored, encrypted);
		assert_eq!(
			bob.session
				.decrypt(1, davey::MediaType::VIDEO, &restored)
				.unwrap(),
			original
		);
	}

	#[test]
	fn sender_report_counts_media_once_a_second() {
		let start = Instant::now();
		let mut report = SenderReport::new(start);
		let packet = Packet {
			header: [0x80, 101, 0, 1, 0, 0, 0x2e, 0xe0, 0, 0, 0, 42],
			payload: vec![0; 100],
		};
		report.sent(&packet);
		assert!(report.build(42, start).is_none());
		let (header, body) = report.build(42, start + Duration::from_secs(1)).unwrap();
		assert_eq!(header, [0x80, 200, 0, 6, 0, 0, 0, 42]);
		assert_eq!(body.len(), 20);
		assert_eq!(&body[8..12], &packet.header[4..8]);
		assert_eq!(&body[12..16], &1u32.to_be_bytes());
		assert_eq!(&body[16..20], &100u32.to_be_bytes());
	}

	#[test]
	fn stream_rate_starts_below_the_cap_and_needs_feedback_to_grow() {
		let start = Instant::now();
		let mut rate = Rate::new(9_000_000, start);
		assert_eq!(rate.target, 2_500_000);
		// No reports: stay at the safe starting rate rather than assuming the uplink is idle.
		assert_eq!(rate.tick(start + Duration::from_secs(4)), None);
		assert_eq!(rate.target, 2_500_000);
		// A healthy report grows the target once the post-start hold has passed.
		rate.observe(
			Some(0),
			None,
			Some(Duration::from_millis(30)),
			start + Duration::from_secs(4),
		);
		assert_eq!(rate.tick(start + Duration::from_secs(5)), Some(2_700_000));
	}

	#[test]
	fn stream_rate_cuts_on_loss_and_holds_before_recovering() {
		let start = Instant::now();
		let mut rate = Rate::new(9_000_000, start);
		rate.target = 6_000_000;
		rate.observe(Some(64), None, None, start + Duration::from_secs(1));
		assert_eq!(rate.tick(start + Duration::from_secs(2)), Some(5_100_000));
		rate.observe(Some(0), None, None, start + Duration::from_secs(3));
		assert_eq!(rate.tick(start + Duration::from_secs(4)), None);
		rate.observe(Some(0), None, None, start + Duration::from_secs(5));
		assert_eq!(rate.tick(start + Duration::from_secs(6)), Some(5_508_000));
	}

	#[test]
	fn stream_rate_needs_two_slow_round_trips_and_honors_remb() {
		let start = Instant::now();
		let mut rate = Rate::new(9_000_000, start);
		rate.target = 6_000_000;
		rate.observe(Some(0), None, Some(Duration::from_millis(30)), start);
		assert!(rate.tick(start + Duration::from_secs(1)).is_none());
		rate.observe(
			Some(0),
			None,
			Some(Duration::from_millis(120)),
			start + Duration::from_secs(2),
		);
		assert!(rate.tick(start + Duration::from_secs(3)).is_none());
		rate.observe(
			Some(0),
			None,
			Some(Duration::from_millis(120)),
			start + Duration::from_secs(4),
		);
		assert_eq!(rate.tick(start + Duration::from_secs(5)), Some(5_100_000));
		rate.observe(None, Some(4_000_000), None, start + Duration::from_secs(6));
		assert_eq!(rate.tick(start + Duration::from_secs(7)), Some(3_200_000));
	}
}
