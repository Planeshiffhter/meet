-- The existence of this row is the user's explicit opt-in.
-- Names, consent records, and embeddings are kept in one authenticated ciphertext.
CREATE TABLE IF NOT EXISTS voiceprint_vault (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    sealed_profiles BLOB NOT NULL CHECK (length(sealed_profiles) <= 262144)
);
