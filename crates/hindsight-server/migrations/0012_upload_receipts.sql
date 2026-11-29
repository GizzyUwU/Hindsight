-- Upload receipts (see `hindsight_core::receipt` and `receipts.rs`). The server hands a
-- device a receipt after an upload, and the device seals it into its chain: an event sealed
-- after it can't be dated long before it.
--
-- `receipts_missed` counts the uploads in a row that carried events made after the newest
-- receipt was handed out, but not that receipt. A genuine client misses one when a response
-- got lost; a client that keeps leaving them out is for a reviewer to look at.
ALTER TABLE devices
    ADD COLUMN receipt_issued_at  timestamptz,  -- the newest receipt handed to the device
    ADD COLUMN receipt_chained_at timestamptz,  -- the newest valid one sealed in its chain
    ADD COLUMN receipts_missed    integer NOT NULL DEFAULT 0 CHECK (receipts_missed >= 0);
