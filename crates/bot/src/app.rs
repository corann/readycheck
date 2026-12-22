use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use readycheck_core::realm::Realm;
use readycheck_core::{Region, Season};
use readycheck_storage::Store;
use readycheck_wowapi::blizzard::BlizzardClient;
use readycheck_wowapi::raiderio::RaiderIoClient;
use readycheck_wowapi::wago::QuestLines;
use tokio::sync::RwLock;

/// Shared application state, available to commands and background jobs.
pub struct App {
    pub store: Store,
    /// Shared HTTP client (generic User-Agent, timeouts).
    pub http: reqwest::Client,
    pub raiderio: RaiderIoClient,
    pub blizzard: Option<BlizzardClient>,
    pub region: Region,
    pub expansion_id: u32,
    /// Servers the bot answers in; empty means everywhere.
    pub allowed_guilds: Vec<u64>,
    /// Held while a `/sync` runs, so that only one runs at a time.
    pub manual_sync: tokio::sync::Mutex<()>,
    /// Held while stale characters are refreshed, so that a second caller waits for the result
    /// instead of requesting the same data again.
    pub refresh: tokio::sync::Mutex<()>,
    /// Time zone for start times typed into `/readycheck`.
    pub timezone: jiff::tz::TimeZone,
    /// Current Mythic+ season, refreshed by the sync job.
    pub season: RwLock<Option<Season>>,
    /// The game's quest lines, loaded at startup and refreshed daily.
    pub quest_lines: RwLock<Option<Arc<QuestLines>>>,
    /// All realms of the region from the Blizzard API (empty without Blizzard credentials),
    /// for realm autocomplete; loaded at startup and refreshed daily.
    pub realms: RwLock<Arc<Vec<Realm>>>,
    /// Whether the Discord gateway is connected (for the readiness probe).
    pub gateway_connected: AtomicBool,
}

pub type Data = Arc<App>;
