//! Flight recorder storage: episodes with their per-second evidence, and
//! 10-second aggregates, each with its own retention.

use rusqlite::{params, Row};
use serde::{Deserialize, Serialize};

use super::{enum_parse, enum_text, Store, StoreError};
use crate::model::NetworkId;
use crate::recorder::{ms, Episode, EpisodeId, Layer, RecorderRetention, Second, Verdict};

fn json_error(e: serde_json::Error) -> StoreError {
    StoreError::Sqlite(format!("recorder data could not be (de)serialized: {e}"))
}

const EPISODE_COLUMNS: &str = "id, network_id, started_at, ended_at, kind, verdict, seconds";

/// The columns of [`EPISODE_COLUMNS`] as an episode, plus its seconds blob.
fn episode_row(r: &Row) -> rusqlite::Result<(Episode, Vec<u8>)> {
    let kind: String = r.get(4)?;
    let verdict: String = r.get(5)?;
    let bad = |e: String| {
        rusqlite::Error::FromSqlConversionFailure(4, rusqlite::types::Type::Text, e.into())
    };
    let kind = enum_parse(&kind).map_err(|e| bad(e.to_string()))?;
    let verdict: Verdict = serde_json::from_str(&verdict).map_err(|e| bad(e.to_string()))?;
    Ok((
        Episode {
            id: Some(EpisodeId(r.get(0)?)),
            network_id: r.get::<_, Option<i64>>(1)?.map(NetworkId),
            started_at: r.get(2)?,
            ended_at: r.get(3)?,
            kind,
            verdict,
        },
        r.get(6)?,
    ))
}

impl Store {
    /// Store an episode with the seconds that evidence it, as written (the
    /// episode's own `id` is ignored). Returns the new id.
    pub async fn insert_episode(
        &self,
        e: &Episode,
        seconds: &[Second],
    ) -> Result<EpisodeId, StoreError> {
        let verdict = serde_json::to_string(&e.verdict).map_err(json_error)?;
        let seconds = serde_json::to_vec(seconds).map_err(json_error)?;
        let (network, started, ended) = (e.network_id.map(|n| n.0), e.started_at, e.ended_at);
        let (kind, culprit, confidence) = (
            enum_text(&e.kind),
            enum_text(&e.verdict.culprit),
            enum_text(&e.verdict.confidence),
        );
        self.db
            .call(move |c| {
                c.execute(
                    "INSERT INTO recorder_episodes(network_id, started_at, ended_at, kind, culprit, confidence, verdict, seconds)
                     VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![network, started, ended, kind, culprit, confidence, verdict, seconds],
                )?;
                Ok(EpisodeId(c.last_insert_rowid()))
            })
            .await
    }

    /// Episodes overlapping `[from, to)`, newest first; all networks when
    /// `network` is `None`. An episode counts while `started_at < to` and
    /// `ended_at >= from`.
    pub async fn episodes(
        &self,
        network: Option<NetworkId>,
        from: i64,
        to: i64,
    ) -> Result<Vec<Episode>, StoreError> {
        let network = network.map(|n| n.0);
        self.db
            .call(move |c| {
                let mut st = c.prepare(&format!(
                    "SELECT {EPISODE_COLUMNS} FROM recorder_episodes
                     WHERE (?1 IS NULL OR network_id = ?1) AND started_at < ?3 AND ended_at >= ?2
                     ORDER BY started_at DESC, id DESC"
                ))?;
                let rows = st.query_map(params![network, from, to], episode_row)?;
                rows.map(|r| r.map(|(e, _)| e)).collect()
            })
            .await
    }

    /// One episode with its seconds, as stored.
    pub async fn episode(
        &self,
        id: EpisodeId,
    ) -> Result<Option<(Episode, Vec<Second>)>, StoreError> {
        let found = self
            .db
            .call(move |c| {
                let mut st = c.prepare(&format!(
                    "SELECT {EPISODE_COLUMNS} FROM recorder_episodes WHERE id = ?1"
                ))?;
                let mut rows = st.query_map([id.0], episode_row)?;
                rows.next().transpose()
            })
            .await?;
        found
            .map(|(e, blob)| Ok((e, serde_json::from_slice(&blob).map_err(json_error)?)))
            .transpose()
    }

    /// Store 10-second aggregates in one transaction.
    pub async fn insert_aggregates(&self, rows: &[Aggregate]) -> Result<(), StoreError> {
        if rows.is_empty() {
            return Ok(());
        }
        let rows = rows.to_vec();
        self.db
            .call(move |c| {
                let tx = c.transaction()?;
                {
                    let mut ins = tx.prepare(
                        "INSERT INTO recorder_aggregates(network_id, layer, bucket_start, min_ms, avg_ms, max_ms, sent, lost)
                         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    )?;
                    for a in &rows {
                        ins.execute(params![
                            a.network_id.map(|n| n.0),
                            enum_text(&a.layer),
                            a.bucket_start,
                            a.min_ms,
                            a.avg_ms,
                            a.max_ms,
                            a.sent,
                            a.lost
                        ])?;
                    }
                }
                tx.commit()
            })
            .await
    }

    /// Aggregates with `from <= bucket_start < to`, oldest first; all
    /// networks when `network` is `None`.
    pub async fn aggregates(
        &self,
        network: Option<NetworkId>,
        from: i64,
        to: i64,
    ) -> Result<Vec<Aggregate>, StoreError> {
        let network = network.map(|n| n.0);
        self.db
            .call_store(move |c| {
                let mut st = c.prepare(
                    "SELECT network_id, layer, bucket_start, min_ms, avg_ms, max_ms, sent, lost
                     FROM recorder_aggregates
                     WHERE (?1 IS NULL OR network_id = ?1) AND bucket_start >= ?2 AND bucket_start < ?3
                     ORDER BY bucket_start, layer",
                )?;
                let rows = st.query_map(params![network, from, to], |r| {
                    Ok((
                        r.get::<_, Option<i64>>(0)?,
                        r.get::<_, String>(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                        r.get(7)?,
                    ))
                })?;
                let mut out = Vec::new();
                for row in rows {
                    let (network_id, layer, bucket_start, min_ms, avg_ms, max_ms, sent, lost) =
                        row?;
                    out.push(Aggregate {
                        network_id: network_id.map(NetworkId),
                        layer: enum_parse(&layer)?,
                        bucket_start,
                        min_ms,
                        avg_ms,
                        max_ms,
                        sent,
                        lost,
                    });
                }
                Ok(out)
            })
            .await
    }

    /// When the recorder was recording, as half-open `[start, end)` Unix-ms
    /// spans in ascending order, clipped to `[from, to)`. The router layer is
    /// probed every tick while recording and connected, so its buckets mark
    /// recorded time; buckets at most 15 s apart join into one span.
    pub async fn recorded_spans(&self, from: i64, to: i64) -> Result<Vec<(i64, i64)>, StoreError> {
        const BUCKET_MS: i64 = 10_000;
        const JOIN_MS: i64 = 15_000;
        let starts: Vec<i64> = self
            .db
            .call_store(move |c| {
                let mut st = c.prepare(
                    "SELECT bucket_start FROM recorder_aggregates
                     WHERE layer = 'router' AND bucket_start >= ?1 - 10000 AND bucket_start < ?2
                     ORDER BY bucket_start",
                )?;
                let rows = st.query_map(params![from, to], |r| r.get::<_, i64>(0))?;
                Ok(rows.collect::<Result<Vec<_>, _>>()?)
            })
            .await?;
        let mut merged: Vec<(i64, i64)> = Vec::new();
        let mut prev = i64::MIN;
        for s in starts {
            match merged.last_mut() {
                Some(last) if s.saturating_sub(prev) <= JOIN_MS => last.1 = s + BUCKET_MS,
                _ => merged.push((s, s + BUCKET_MS)),
            }
            prev = s;
        }
        Ok(merged
            .into_iter()
            .map(|(a, b)| (a.max(from), b.min(to)))
            .filter(|(a, b)| a < b)
            .collect())
    }

    /// Delete aggregates older than `r.aggregates` and episodes that ended
    /// before `r.episodes`, in one transaction.
    pub async fn prune_recorder(&self, now: i64, r: &RecorderRetention) -> Result<(), StoreError> {
        let aggregates = now.saturating_sub(ms(r.aggregates));
        let episodes = now.saturating_sub(ms(r.episodes));
        self.db
            .call(move |c| {
                let tx = c.transaction()?;
                tx.execute(
                    "DELETE FROM recorder_aggregates WHERE bucket_start < ?1",
                    [aggregates],
                )?;
                tx.execute(
                    "DELETE FROM recorder_episodes WHERE ended_at < ?1",
                    [episodes],
                )?;
                tx.commit()
            })
            .await
    }
}

/// One 10-second bucket of one layer's probes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Aggregate {
    pub network_id: Option<NetworkId>,
    pub layer: Layer,
    pub bucket_start: i64,
    pub min_ms: Option<f64>,
    pub avg_ms: Option<f64>,
    pub max_ms: Option<f64>,
    pub sent: u32,
    pub lost: u32,
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::recorder::testutil::sec;
    use crate::recorder::{
        Confidence, Culprit, Episode, EpisodeKind, Evidence, Probe, RecorderRetention, Second,
        Verdict,
    };
    use crate::store::{Db, Store};

    const DAY: i64 = 86_400_000;

    fn store() -> (Db, Store) {
        let db = Db::open_in_memory().unwrap();
        (db.clone(), Store::new(db))
    }

    fn episode(network: Option<i64>, started_at: i64, ended_at: i64) -> Episode {
        Episode {
            id: None,
            network_id: network.map(NetworkId),
            started_at,
            ended_at,
            kind: EpisodeKind::Outage,
            verdict: Verdict {
                culprit: Culprit::ModemOrUpstream,
                sub_cause: None,
                confidence: Confidence::Medium,
                missing: vec![],
                evidence: vec![Evidence {
                    at: started_at,
                    layer: Some(Layer::Upstream),
                    text: "No answer from the modem.".into(),
                }],
            },
        }
    }

    fn aggregate(network: Option<i64>, bucket_start: i64) -> Aggregate {
        Aggregate {
            network_id: network.map(NetworkId),
            layer: Layer::Isp,
            bucket_start,
            min_ms: Some(1.0),
            avg_ms: Some(2.5),
            max_ms: None,
            sent: 10,
            lost: 3,
        }
    }

    async fn count(db: &Db, sql: &'static str) -> i64 {
        db.call(move |c| c.query_row(sql, [], |r| r.get(0)))
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn an_episode_round_trips_with_its_seconds() {
        let (db, store) = store();
        let mut marker = sec(7);
        marker.at += 1; // the long-episode marker sits off the 1 s grid
        let mut odd = sec(5);
        odd.internet = Probe::Answered {
            rtt_ms: 0.1 + 0.2 + 1.0 / 3.0,
        };
        odd.portal = Some(true);
        let seconds: Vec<Second> = vec![sec(1), odd, marker];
        let e = episode(None, 1_000, 7_000);
        let id = store.insert_episode(&e, &seconds).await.unwrap();

        let (back, back_seconds) = store.episode(id).await.unwrap().unwrap();
        assert_eq!(
            back,
            Episode {
                id: Some(id),
                ..e.clone()
            }
        );
        assert_eq!(back_seconds, seconds, "seconds are stored verbatim");
        assert_eq!(store.episode(EpisodeId(id.0 + 1)).await.unwrap(), None);

        // The searchable columns use the serde names of the enums.
        let row: (String, String, String) = db
            .call(|c| {
                c.query_row(
                    "SELECT kind, culprit, confidence FROM recorder_episodes",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
            })
            .await
            .unwrap();
        assert_eq!(
            row,
            ("outage".into(), "modem_or_upstream".into(), "medium".into())
        );
    }

    #[tokio::test]
    async fn episodes_overlapping_the_range_come_newest_first() {
        let (db, store) = store();
        db.call(|c| {
            c.execute_batch(
                "INSERT INTO networks(id, gateway_mac, subnet, first_seen, last_seen) VALUES(1, 'aa', 'x', 1, 1);
                 INSERT INTO networks(id, gateway_mac, subnet, first_seen, last_seen) VALUES(2, 'bb', 'y', 1, 1);",
            )
        })
        .await
        .unwrap();
        let before = store
            .insert_episode(&episode(Some(1), 100, 198), &[])
            .await
            .unwrap();
        let ends_at_from = store
            .insert_episode(&episode(Some(1), 100, 200), &[])
            .await
            .unwrap();
        let straddles_from = store
            .insert_episode(&episode(Some(1), 150, 250), &[])
            .await
            .unwrap();
        let inside = store
            .insert_episode(&episode(Some(1), 300, 320), &[])
            .await
            .unwrap();
        let other_network = store
            .insert_episode(&episode(Some(2), 310, 330), &[])
            .await
            .unwrap();
        let unknown_network = store
            .insert_episode(&episode(None, 320, 340), &[])
            .await
            .unwrap();
        let at_to = store
            .insert_episode(&episode(Some(1), 400, 420), &[])
            .await
            .unwrap();

        let ids = |v: Vec<Episode>| v.into_iter().map(|e| e.id.unwrap()).collect::<Vec<_>>();
        let all = ids(store.episodes(None, 200, 400).await.unwrap());
        assert_eq!(
            all,
            vec![
                unknown_network,
                other_network,
                inside,
                straddles_from,
                ends_at_from
            ]
        );
        let one = ids(store.episodes(Some(NetworkId(1)), 200, 400).await.unwrap());
        assert_eq!(one, vec![inside, straddles_from, ends_at_from]);
        // The range is [from, to): one starting at `to` or ending before
        // `from` is out.
        assert!(!all.contains(&before) && !all.contains(&at_to));
    }

    #[tokio::test]
    async fn aggregates_come_back_by_network_and_time() {
        let (_db, store) = store();
        store
            .insert_aggregates(&[
                aggregate(None, 10_000),
                aggregate(None, 20_000),
                aggregate(None, 30_000),
            ])
            .await
            .unwrap();
        store.insert_aggregates(&[]).await.unwrap();
        let got = store.aggregates(None, 10_000, 30_000).await.unwrap();
        assert_eq!(got, vec![aggregate(None, 10_000), aggregate(None, 20_000)]);
        assert!(store
            .aggregates(Some(NetworkId(9)), 0, 100_000)
            .await
            .unwrap()
            .is_empty());
    }

    fn layer_bucket(layer: Layer, bucket_start: i64) -> Aggregate {
        Aggregate {
            layer,
            ..aggregate(None, bucket_start)
        }
    }

    #[tokio::test]
    async fn recorded_spans_merge_buckets_up_to_15_s_apart() {
        let (_db, store) = store();
        let rows: Vec<_> = [0, 10_000, 20_000, 50_000]
            .into_iter()
            .map(|t| layer_bucket(Layer::Router, t))
            .collect();
        store.insert_aggregates(&rows).await.unwrap();
        assert_eq!(
            store.recorded_spans(0, 100_000).await.unwrap(),
            vec![(0, 30_000), (50_000, 60_000)]
        );
    }

    #[tokio::test]
    async fn recorded_spans_ignore_other_layers() {
        let (_db, store) = store();
        store
            .insert_aggregates(&[layer_bucket(Layer::Internet, 0)])
            .await
            .unwrap();
        assert!(store.recorded_spans(0, 100_000).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn recorded_spans_are_clipped_to_the_range() {
        let (_db, store) = store();
        let rows = [
            layer_bucket(Layer::Router, 0),
            layer_bucket(Layer::Router, 10_000),
        ];
        store.insert_aggregates(&rows).await.unwrap();
        assert_eq!(
            store.recorded_spans(5_000, 12_000).await.unwrap(),
            vec![(5_000, 12_000)]
        );
    }

    #[tokio::test]
    async fn prune_drops_old_episodes_and_aggregates_by_their_own_retention() {
        let (db, store) = store();
        let now = 100 * DAY;
        // Aggregates keep 7 days, episodes 30: a 10-day-old aggregate goes
        // while a 10-day-old episode stays.
        store
            .insert_aggregates(&[
                aggregate(None, now - 10 * DAY),
                aggregate(None, now - 6 * DAY),
            ])
            .await
            .unwrap();
        for age in [40, 10] {
            store
                .insert_episode(
                    &episode(None, now - age * DAY, now - age * DAY + 60_000),
                    &[],
                )
                .await
                .unwrap();
        }

        store
            .prune_recorder(now, &RecorderRetention::default())
            .await
            .unwrap();
        assert_eq!(
            count(&db, "SELECT COUNT(*) FROM recorder_aggregates").await,
            1
        );
        assert_eq!(
            count(&db, "SELECT COUNT(*) FROM recorder_episodes").await,
            1
        );
        let left = store.episodes(None, 0, i64::MAX).await.unwrap();
        assert_eq!(left[0].started_at, now - 10 * DAY);

        // Raised retention (the private build) keeps more.
        let long = RecorderRetention {
            aggregates: Duration::from_secs(400 * 86_400),
            episodes: Duration::from_secs(400 * 86_400),
        };
        store.prune_recorder(now, &long).await.unwrap();
        assert_eq!(
            count(&db, "SELECT COUNT(*) FROM recorder_aggregates").await,
            1
        );
        assert_eq!(
            count(&db, "SELECT COUNT(*) FROM recorder_episodes").await,
            1
        );
    }

    #[tokio::test]
    async fn retention_of_duration_max_keeps_everything() {
        let (db, store) = store();
        let now = 100 * DAY;
        store
            .insert_aggregates(&[aggregate(None, 1), aggregate(None, now - 1)])
            .await
            .unwrap();
        for (from, to) in [(1, 2), (now - 2, now - 1)] {
            store
                .insert_episode(&episode(None, from, to), &[])
                .await
                .unwrap();
        }
        let forever = RecorderRetention {
            aggregates: Duration::MAX,
            episodes: Duration::MAX,
        };
        store.prune_recorder(now, &forever).await.unwrap();
        assert_eq!(
            count(&db, "SELECT COUNT(*) FROM recorder_aggregates").await,
            2
        );
        assert_eq!(
            count(&db, "SELECT COUNT(*) FROM recorder_episodes").await,
            2
        );
    }

    #[tokio::test]
    async fn delete_all_data_clears_recorder_tables() {
        let (db, store) = store();
        store
            .insert_episode(&episode(None, 1, 2), &[sec(1)])
            .await
            .unwrap();
        store
            .insert_aggregates(&[aggregate(None, 0)])
            .await
            .unwrap();
        store.reset_all().await.unwrap();
        assert_eq!(
            count(&db, "SELECT COUNT(*) FROM recorder_episodes").await,
            0
        );
        assert_eq!(
            count(&db, "SELECT COUNT(*) FROM recorder_aggregates").await,
            0
        );
    }

    #[tokio::test]
    async fn deleting_a_network_keeps_its_episodes_as_unknown_network() {
        let (db, store) = store();
        db.call(|c| {
            c.execute_batch(
                "INSERT INTO networks(id, gateway_mac, subnet, first_seen, last_seen) VALUES(1, 'aa', 'x', 1, 1);",
            )
        })
        .await
        .unwrap();
        store
            .insert_episode(&episode(Some(1), 1, 2), &[])
            .await
            .unwrap();
        db.call(|c| c.execute("DELETE FROM networks WHERE id = 1", []))
            .await
            .unwrap();
        let left = store.episodes(None, 0, 10).await.unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].network_id, None);
    }

    #[tokio::test]
    async fn upgrade_from_v3_keeps_existing_data() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("v3.db");
        drop(Db::open(&p).unwrap());
        {
            // Turn the fresh file back into a v3 one with data in it.
            let c = rusqlite::Connection::open(&p).unwrap();
            c.execute_batch(
                "DROP TABLE recorder_episodes;
                 DROP TABLE recorder_aggregates;
                 INSERT INTO networks(id, gateway_mac, subnet, first_seen, last_seen) VALUES(1, 'aa', '10.0.0.0/24', 1, 1);
                 INSERT INTO devices(id, network_id, last_ip, name, deep_scanned_at, first_seen, last_seen)
                     VALUES(7, 1, '10.0.0.7', 'kept', 42, 1, 1);
                 INSERT INTO samples VALUES(1, 'gateway', 'rtt_ms', 5, 2.0);
                 PRAGMA user_version = 3;",
            )
            .unwrap();
        }
        let db = Db::open(&p).unwrap();
        assert_eq!(count(&db, "PRAGMA user_version").await, 4);
        assert!(dir.path().join("v3.db.bak").exists());
        assert_eq!(
            count(
                &db,
                "SELECT COUNT(*) FROM devices WHERE name = 'kept' AND deep_scanned_at = 42"
            )
            .await,
            1
        );
        assert_eq!(count(&db, "SELECT COUNT(*) FROM samples").await, 1);
        assert_eq!(count(&db, "SELECT COUNT(*) FROM networks").await, 1);

        let store = Store::new(db);
        let id = store
            .insert_episode(&episode(Some(1), 1, 2), &[sec(1)])
            .await
            .unwrap();
        assert!(store.episode(id).await.unwrap().is_some());
    }
}
