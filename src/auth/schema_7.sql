-- Neu in Fassung 7: Anmeldung mit einem Discord-Konto.
CREATE TABLE discord (
    client TEXT NOT NULL,
    secret TEXT NOT NULL,
    second INTEGER NOT NULL
) STRICT;
-- Bots, deren Server ihre Verwalter selbst einstellen duerfen.
CREATE TABLE open_bots (
    bot TEXT PRIMARY KEY
) STRICT, WITHOUT ROWID;
-- Angemeldete Gaeste. `servers` sind die Server, die sie bei der Anmeldung verwalteten.
CREATE TABLE guests (
    id TEXT PRIMARY KEY,
    user TEXT NOT NULL,
    name TEXT NOT NULL,
    servers TEXT NOT NULL,
    created INTEGER NOT NULL
) STRICT;
CREATE INDEX guests_of_user ON guests (user);
