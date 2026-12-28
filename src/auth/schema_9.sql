-- Neu in Fassung 9: Regeln fuer Passwoerter, genaue Adressen der eigenen Geraete und was
-- jedes Konto fuer sich selbst einstellt.
ALTER TABLE policy ADD COLUMN length INTEGER NOT NULL DEFAULT 12;
-- Ob jedes Konto die Auslastung des Servers sieht.
ALTER TABLE policy ADD COLUMN load INTEGER NOT NULL DEFAULT 0;
-- Das Passwort war beim letzten Anmelden kuerzer als verlangt.
ALTER TABLE accounts ADD COLUMN short INTEGER NOT NULL DEFAULT 0;
-- `source` steht fuer ein ganzes Netz, diese beiden fuer genau ein Geraet: beim Anmelden
-- und zuletzt.
ALTER TABLE sessions ADD COLUMN address TEXT NOT NULL DEFAULT '';
ALTER TABLE sessions ADD COLUMN latest TEXT NOT NULL DEFAULT '';
CREATE TABLE tastes (
    account TEXT NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    key TEXT NOT NULL,
    value TEXT NOT NULL,
    PRIMARY KEY (account, key)
) STRICT, WITHOUT ROWID;
