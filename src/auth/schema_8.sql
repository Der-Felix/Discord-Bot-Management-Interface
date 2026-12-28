-- Neu in Fassung 8: Datenschutz und Sicherungen an einem zweiten Ort.
-- Einzelne Einstellungen fuer das ganze Dashboard.
CREATE TABLE settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
) STRICT, WITHOUT ROWID;
-- Namen geloeschter und umbenannter Konten, bis sie auch aus dem Verlauf verschwinden.
CREATE TABLE former (
    name TEXT NOT NULL,
    at INTEGER NOT NULL
) STRICT;
