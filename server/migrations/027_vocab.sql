-- v22 WP-C stretch: term list of the full-text index for "Did you mean" (terms are porter stems).
CREATE VIRTUAL TABLE IF NOT EXISTS messages_vocab USING fts5vocab(messages_fts, 'row');
