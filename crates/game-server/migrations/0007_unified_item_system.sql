-- 《仙盟斩道》 XianItem Unified Inventory Container & Item Ledger Schema (v7)
-- Consolidates all 9 scattered item storage columns/tables into canonical `ItemDefId` stacks
-- (`bag` + `warehouse`), backfills `item_def_id` on instance tables, and adds `item_ledger_logs`.

CREATE TABLE IF NOT EXISTS character_inventory_stacks (
    owner_char_id INTEGER NOT NULL REFERENCES characters(char_id) ON DELETE CASCADE,
    container TEXT NOT NULL DEFAULT 'bag' CHECK(container IN ('bag', 'warehouse')),
    item_def_id TEXT NOT NULL,
    bound INTEGER NOT NULL DEFAULT 0 CHECK(bound IN (0, 1)),
    count INTEGER NOT NULL DEFAULT 0 CHECK(count >= 0),
    updated_at INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (owner_char_id, container, item_def_id, bound)
);
CREATE INDEX IF NOT EXISTS idx_char_inv_stacks_owner_container
    ON character_inventory_stacks(owner_char_id, container);
CREATE INDEX IF NOT EXISTS idx_char_inv_stacks_item_def
    ON character_inventory_stacks(item_def_id);

CREATE TABLE IF NOT EXISTS item_ledger_logs (
    ledger_id INTEGER PRIMARY KEY AUTOINCREMENT,
    char_id INTEGER NOT NULL REFERENCES characters(char_id),
    item_def_id TEXT NOT NULL,
    item_uid INTEGER,
    container TEXT NOT NULL DEFAULT 'bag'
        CHECK(container IN ('bag', 'warehouse', 'equipped', 'market_listing', 'destroyed', 'consumed')),
    delta INTEGER NOT NULL,
    balance_after INTEGER NOT NULL CHECK(balance_after >= 0),
    bound INTEGER NOT NULL DEFAULT 0 CHECK(bound IN (0, 1)),
    reason TEXT NOT NULL,
    counterparty_char_id INTEGER,
    detail_json TEXT NOT NULL DEFAULT '{}',
    created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_item_ledger_char_time
    ON item_ledger_logs(char_id, created_at);
CREATE INDEX IF NOT EXISTS idx_item_ledger_item_def
    ON item_ledger_logs(item_def_id, created_at);
