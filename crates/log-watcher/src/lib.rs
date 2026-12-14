//! Real-time streaming `Client.txt` tail watcher and trade whisper parser for Path of Exile 2.

pub mod parser;
pub mod tailer;

use std::path::PathBuf;

use thiserror::Error;

pub use parser::{LogEvent, TradeDirection, TradeWhisper, parse_log_line};
pub use tailer::{LogTailer, LogWatcherHandle, detect_client_log_path, spawn_watcher};

/// Errors emitted while watching or reading `Client.txt`.
#[derive(Debug, Error)]
pub enum WatchError {
    #[error("failed to watch client log file: {0}")]
    Notify(#[from] notify::Error),
    #[error("I/O error reading client log: {0}")]
    Io(#[from] std::io::Error),
    #[error("Client.txt not found at {0}")]
    NotFound(PathBuf),
}

/// Configuration for the `Client.txt` log watcher.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogWatcherConfig {
    pub path: PathBuf,
}

#[cfg(test)]
mod tests {
    use std::fs::{self, OpenOptions};
    use std::io::Write;
    use std::path::PathBuf;

    use super::*;

    fn temp_log(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "poqol_log_watcher_test_{name}_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir.join("Client.txt")
    }

    #[test]
    fn parses_en_and_ru_incoming_outgoing_and_area_events() {
        let en_in = "2026/12/14 18:10:05 123456 [INFO Client 100] @From <POQ> TradeBuyer: Hi, I would like to buy your Headhunter Heavy Belt listed for 40 divine in Standard (stash tab \"Sell\"; position: left 4, top 9)";
        match parse_log_line(en_in).unwrap() {
            LogEvent::TradeWhisper(w) => {
                assert_eq!(w.timestamp, "18:10:05");
                assert_eq!(w.direction, TradeDirection::Incoming);
                assert_eq!(w.player, "TradeBuyer");
                assert_eq!(w.item_name, "Headhunter Heavy Belt");
                assert_eq!(w.price, "40 divine");
                assert_eq!(w.league, "Standard");
                assert_eq!(w.stash_tab.as_deref(), Some("Sell"));
                assert_eq!(w.stash_pos, Some((4, 9)));
            }
            other => panic!("unexpected event: {other:?}"),
        }

        let ru_in = "2026/12/14 18:12:00 123456 [INFO Client 100] @От кого ПокупательРус: Здравствуйте, хочу купить у вас Лук-истребитель за 5 divine в лиге Standard (секция \"Trade\"; позиция: влево 1, сверху 5)";
        match parse_log_line(ru_in).unwrap() {
            LogEvent::TradeWhisper(w) => {
                assert_eq!(w.direction, TradeDirection::Incoming);
                assert_eq!(w.player, "ПокупательРус");
                assert_eq!(w.item_name, "Лук-истребитель");
                assert_eq!(w.price, "5 divine");
                assert_eq!(w.stash_tab.as_deref(), Some("Trade"));
                assert_eq!(w.stash_pos, Some((1, 5)));
            }
            other => panic!("unexpected event: {other:?}"),
        }

        let en_out = "2026/12/14 18:13:00 123456 [INFO Client 100] @To SellerGuy: Hi, I'd like to buy your 10 Exalted Orb for my 1 Divine Orb in Standard";
        match parse_log_line(en_out).unwrap() {
            LogEvent::TradeWhisper(w) => {
                assert_eq!(w.direction, TradeDirection::Outgoing);
                assert_eq!(w.player, "SellerGuy");
                assert_eq!(w.item_name, "10 Exalted Orb");
                assert_eq!(w.price, "1 Divine Orb");
            }
            other => panic!("unexpected event: {other:?}"),
        }

        assert_eq!(
            parse_log_line(
                "2026/12/14 18:13:05 1 [INFO Client 1] : TradeBuyer has joined the area."
            ),
            Some(LogEvent::PlayerJoinedArea {
                player: "TradeBuyer".to_owned()
            })
        );
        assert_eq!(
            parse_log_line("2026/12/14 18:13:10 1 [INFO Client 1] : Покупатель покинула область."),
            Some(LogEvent::PlayerLeftArea {
                player: "Покупатель".to_owned()
            })
        );
        assert_eq!(
            parse_log_line("2026/12/14 18:13:15 1 [INFO Client 1] : Вы вошли в область Убежище."),
            Some(LogEvent::ZoneChanged {
                area: "Убежище".to_owned()
            })
        );
        assert_eq!(
            parse_log_line("2026/12/14 18:13:20 1 [INFO Client 1] @From Friend: wanna map?"),
            None
        );
    }

    #[test]
    fn tailer_seeks_to_end_handles_partial_lines_and_rotation() {
        let log_path = temp_log("incremental");
        fs::write(
            &log_path,
            "2026/12/14 10:00:00 1 [INFO Client 1] : You have entered Old Zone.\r\n",
        )
        .unwrap();

        let mut tailer = LogTailer::new(log_path.clone(), true).unwrap();
        assert!(tailer.poll_new_events().unwrap().is_empty());

        // Write partial line without trailing newline
        {
            let mut f = OpenOptions::new().append(true).open(&log_path).unwrap();
            f.write_all(b"2026/12/14 10:01:00 1 [INFO Client 1] : You have entered")
                .unwrap();
        }
        assert!(tailer.poll_new_events().unwrap().is_empty());

        // Finish the partial line + append a trade whisper
        {
            let mut f = OpenOptions::new().append(true).open(&log_path).unwrap();
            f.write_all(
                b" Clearfell.\r\n2026/12/14 10:01:05 1 [INFO Client 1] @From Buyer: Hi, I would like to buy your Ring listed for 10 exalted in Standard\r\n",
            )
            .unwrap();
        }
        let events = tailer.poll_new_events().unwrap();
        assert_eq!(events.len(), 2);
        assert_eq!(
            events[0],
            LogEvent::ZoneChanged {
                area: "Clearfell".to_owned()
            }
        );
        assert!(matches!(events[1], LogEvent::TradeWhisper(_)));

        // Truncate/rotate file -> tailer detects smaller len and resets offset to 0
        fs::write(
            &log_path,
            "2026/12/14 11:00:00 1 [INFO Client 1] : You have entered Hideout.\r\n",
        )
        .unwrap();
        let rotated = tailer.poll_new_events().unwrap();
        assert_eq!(
            rotated,
            vec![LogEvent::ZoneChanged {
                area: "Hideout".to_owned()
            }]
        );

        let _ = fs::remove_dir_all(log_path.parent().unwrap());
    }
}
