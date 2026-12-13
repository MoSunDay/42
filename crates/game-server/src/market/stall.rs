//! 天京仙城 (`M01`) Safe-City Stall Manager sharing unified `MarketService` & `MarketListTarget`.

use std::collections::HashMap;
use std::sync::Mutex;

use game_data::GameData;
use shared_proto::GameErrorCode;

use crate::db::{Database, DbError};

use super::gate::MarketListTarget;
use super::listing::MarketService;

#[derive(Debug, Clone)]
pub struct StallView {
    pub owner_char_id: u64,
    pub title: String,
    pub map_id: String,
    pub pos_x: u16,
    pub pos_y: u16,
    pub listing_ids: Vec<u64>,
}

/// Safe-city (`M01` 天京仙城) player stall registry backed by Bing+ ACID market listings.
#[derive(Default)]
pub struct StallManager {
    stalls: Mutex<HashMap<u64, StallView>>,
}

impl StallManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn open_stall(
        &self,
        owner_char_id: u64,
        current_map_id: &str,
        pos_x: u16,
        pos_y: u16,
        title: impl Into<String>,
    ) -> Result<StallView, DbError> {
        if current_map_id != "M01" {
            return Err(DbError::rejected(
                GameErrorCode::BadRequest,
                "仅允许在天京仙城 (M01) 安全区摆摊",
            ));
        }
        let view = StallView {
            owner_char_id,
            title: title.into(),
            map_id: "M01".into(),
            pos_x,
            pos_y,
            listing_ids: Vec::new(),
        };
        self.stalls.lock().unwrap().insert(owner_char_id, view.clone());
        Ok(view)
    }

    /// List either a unique instance (`ItemUid`) or canonical stack item (`ItemDefId`) on an open M01 stall.
    pub fn add_stall_target(
        &self,
        db: &Database,
        data: &GameData,
        owner_char_id: u64,
        target: MarketListTarget,
        price_silver: u64,
    ) -> Result<u64, DbError> {
        if !self.stalls.lock().unwrap().contains_key(&owner_char_id) {
            return Err(DbError::rejected(GameErrorCode::BadRequest, "请先在天京仙城开摊"));
        }
        let lid = MarketService::list_target(db, data, owner_char_id, target, price_silver)?;
        if let Some(st) = self.stalls.lock().unwrap().get_mut(&owner_char_id) {
            st.listing_ids.push(lid);
        }
        Ok(lid)
    }

    pub fn add_stall_item(
        &self,
        db: &Database,
        data: &GameData,
        owner_char_id: u64,
        item_id: u64,
        price_silver: u64,
    ) -> Result<u64, DbError> {
        self.add_stall_target(
            db,
            data,
            owner_char_id,
            MarketListTarget::UniqueInstance { uid: item_id },
            price_silver,
        )
    }

    pub fn buy_from_stall(
        &self,
        db: &Database,
        data: &GameData,
        buyer_char_id: u64,
        stall_owner_char_id: u64,
        listing_id: u64,
    ) -> Result<(u64, u64, u64), DbError> {
        {
            let guard = self.stalls.lock().unwrap();
            let Some(st) = guard.get(&stall_owner_char_id) else {
                return Err(DbError::rejected(GameErrorCode::ListingNotFound, "目标摊位已收摊"));
            };
            if !st.listing_ids.contains(&listing_id) {
                return Err(DbError::rejected(GameErrorCode::ListingNotFound, "该商品不在目标摊位中"));
            }
        }
        let out = MarketService::buy_listing(db, data, buyer_char_id, listing_id)?;
        if let Some(st) = self.stalls.lock().unwrap().get_mut(&stall_owner_char_id) {
            st.listing_ids.retain(|&id| id != listing_id);
        }
        Ok(out)
    }

    pub fn close_stall(&self, db: &Database, owner_char_id: u64) -> Result<(), DbError> {
        let removed = self.stalls.lock().unwrap().remove(&owner_char_id);
        if let Some(st) = removed {
            for lid in st.listing_ids {
                let _ = MarketService::cancel_listing(db, owner_char_id, lid);
            }
        }
        Ok(())
    }

    pub fn list_stalls(&self) -> Vec<StallView> {
        self.stalls.lock().unwrap().values().cloned().collect()
    }
}
