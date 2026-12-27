-- Neu in Fassung 6: Gruppen, Passkeys, E-Mail, befristete Zugaenge, Ablauf von Sitzungen.
ALTER TABLE accounts ADD COLUMN mail TEXT;
ALTER TABLE accounts ADD COLUMN alerts INTEGER NOT NULL DEFAULT 0;
ALTER TABLE accounts ADD COLUMN disabled INTEGER NOT NULL DEFAULT 0;
ALTER TABLE accounts ADD COLUMN expires INTEGER;
ALTER TABLE accounts ADD COLUMN seen INTEGER NOT NULL DEFAULT 0;
UPDATE accounts SET seen = unixepoch();
CREATE UNIQUE INDEX mail_of_account ON accounts (mail);

DELETE FROM sessions;
ALTER TABLE sessions ADD COLUMN seen INTEGER NOT NULL DEFAULT 0;
ALTER TABLE sessions ADD COLUMN proven INTEGER NOT NULL DEFAULT 0;
ALTER TABLE sessions ADD COLUMN device TEXT NOT NULL DEFAULT '';
ALTER TABLE sessions ADD COLUMN source TEXT NOT NULL DEFAULT '';
CREATE INDEX sessions_of_account ON sessions (account);
CREATE TABLE devices (
    account TEXT NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    id TEXT NOT NULL,
    source TEXT NOT NULL,
    seen INTEGER NOT NULL,
    PRIMARY KEY (account, id)
) STRICT, WITHOUT ROWID;

ALTER TABLE invites ADD COLUMN mail TEXT;
ALTER TABLE invites ADD COLUMN uses INTEGER NOT NULL DEFAULT 1;
ALTER TABLE invites ADD COLUMN lasts INTEGER;
ALTER TABLE invites ADD COLUMN by TEXT REFERENCES accounts (id) ON DELETE CASCADE;
ALTER TABLE history ADD COLUMN source TEXT NOT NULL DEFAULT '';
CREATE INDEX history_by_kind ON history (bot = '');
ALTER TABLE policy ADD COLUMN idle INTEGER NOT NULL DEFAULT 43200;
ALTER TABLE policy ADD COLUMN inactive INTEGER NOT NULL DEFAULT 7776000;
ALTER TABLE policy ADD COLUMN leaked INTEGER NOT NULL DEFAULT 1;

CREATE TABLE groups (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    key TEXT NOT NULL UNIQUE,
    note TEXT NOT NULL,
    bots INTEGER NOT NULL,
    users INTEGER NOT NULL,
    history INTEGER NOT NULL
) STRICT;
CREATE TABLE members (
    account TEXT NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    grp TEXT NOT NULL REFERENCES groups (id) ON DELETE CASCADE,
    PRIMARY KEY (account, grp)
) STRICT, WITHOUT ROWID;
CREATE INDEX members_of_group ON members (grp);
CREATE TABLE group_rights (
    grp TEXT NOT NULL REFERENCES groups (id) ON DELETE CASCADE,
    bot TEXT NOT NULL,
    level INTEGER NOT NULL,
    PRIMARY KEY (grp, bot)
) STRICT, WITHOUT ROWID;
CREATE TABLE invite_groups (
    invite TEXT NOT NULL REFERENCES invites (id) ON DELETE CASCADE,
    grp TEXT NOT NULL REFERENCES groups (id) ON DELETE CASCADE,
    PRIMARY KEY (invite, grp)
) STRICT, WITHOUT ROWID;

CREATE TABLE passkeys (
    id TEXT PRIMARY KEY,
    account TEXT NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    place TEXT NOT NULL,
    kind INTEGER NOT NULL,
    key BLOB NOT NULL,
    counter INTEGER NOT NULL,
    created INTEGER NOT NULL,
    used INTEGER
) STRICT;
CREATE INDEX passkeys_of_account ON passkeys (account);

-- Noch nicht bestaetigte Adressen.
CREATE TABLE addresses (
    id TEXT PRIMARY KEY,
    account TEXT NOT NULL UNIQUE REFERENCES accounts (id) ON DELETE CASCADE,
    mail TEXT NOT NULL,
    expires INTEGER NOT NULL
) STRICT;
CREATE TABLE mailer (
    host TEXT NOT NULL,
    port INTEGER NOT NULL,
    tls TEXT NOT NULL,
    user TEXT NOT NULL,
    password TEXT,
    sender TEXT NOT NULL
) STRICT;
-- Zugaenge fuer die Ueberwachung, nur als Pruefsumme.
CREATE TABLE watchers (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    created INTEGER NOT NULL,
    used INTEGER
) STRICT;
