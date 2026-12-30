-- Aufbau der Datenbank, wie ihn veroeffentlichte Versionen angelegt haben, Stueck fuer Stueck
-- aus den Git-Tags uebernommen. Nie anpassen: Damit pruefen die Tests, ob echte alte
-- Datenbanken ein Update ueberstehen. Fuer eine neue Fassung kommt unten ein Stueck dazu, und
-- eine Zeile in PARTS in old.rs.

-- @bots
CREATE TABLE bots (
    id TEXT PRIMARY KEY,
    position INTEGER NOT NULL,
    name TEXT NOT NULL,
    modules TEXT NOT NULL,
    rules TEXT NOT NULL,
    token TEXT,
    ai_key TEXT,
    presence TEXT NOT NULL,
    user_id INTEGER,
    running INTEGER NOT NULL
) STRICT;
CREATE TABLE data (
    bot TEXT NOT NULL REFERENCES bots (id) ON DELETE CASCADE,
    module TEXT NOT NULL,
    guild INTEGER NOT NULL,
    field TEXT NOT NULL,
    key TEXT NOT NULL,
    value TEXT NOT NULL,
    PRIMARY KEY (bot, module, guild, field, key)
) STRICT, WITHOUT ROWID;

-- @login
CREATE TABLE login (
    one INTEGER PRIMARY KEY CHECK (one = 1),
    hash TEXT NOT NULL
) STRICT;
CREATE TABLE sessions (
    id TEXT PRIMARY KEY,
    created INTEGER NOT NULL
) STRICT;

-- @accounts
CREATE TABLE accounts (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    key TEXT NOT NULL UNIQUE,
    hash TEXT,
    admin INTEGER NOT NULL,
    bots INTEGER NOT NULL,
    created INTEGER NOT NULL
) STRICT;
CREATE TABLE sessions (
    id TEXT PRIMARY KEY,
    account TEXT NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    created INTEGER NOT NULL
) STRICT;
CREATE TABLE invites (
    id TEXT PRIMARY KEY,
    account TEXT UNIQUE REFERENCES accounts (id) ON DELETE CASCADE,
    admin INTEGER NOT NULL,
    bots INTEGER NOT NULL,
    expires INTEGER NOT NULL
) STRICT;
CREATE TABLE rights (
    account TEXT NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    bot TEXT NOT NULL,
    level INTEGER NOT NULL,
    PRIMARY KEY (account, bot)
) STRICT, WITHOUT ROWID;
CREATE TABLE history (
    at INTEGER NOT NULL,
    who TEXT NOT NULL,
    bot TEXT NOT NULL,
    what TEXT NOT NULL
) STRICT;

-- @second
CREATE TABLE second (
    account TEXT PRIMARY KEY REFERENCES accounts (id) ON DELETE CASCADE,
    secret TEXT NOT NULL,
    active INTEGER NOT NULL,
    step INTEGER NOT NULL
) STRICT;
CREATE TABLE spares (
    account TEXT NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    id TEXT NOT NULL,
    PRIMARY KEY (account, id)
) STRICT, WITHOUT ROWID;
CREATE TABLE policy (second INTEGER NOT NULL) STRICT;
INSERT INTO policy VALUES (0);

-- @uptime
CREATE TABLE status (
    bot TEXT PRIMARY KEY,
    shown INTEGER NOT NULL DEFAULT 0,
    hook TEXT,
    seen INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE TABLE uptime (
    bot TEXT NOT NULL,
    day INTEGER NOT NULL,
    up INTEGER NOT NULL,
    down INTEGER NOT NULL,
    PRIMARY KEY (bot, day)
) STRICT, WITHOUT ROWID;
CREATE TABLE outages (
    id INTEGER PRIMARY KEY,
    bot TEXT NOT NULL,
    started INTEGER NOT NULL,
    ended INTEGER,
    told INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE INDEX outages_of_bot ON outages (bot, started);
CREATE TABLE incidents (
    id INTEGER PRIMARY KEY,
    bot TEXT NOT NULL,
    kind TEXT NOT NULL,
    title TEXT NOT NULL,
    text TEXT NOT NULL,
    started INTEGER NOT NULL,
    ended INTEGER
) STRICT;
CREATE INDEX incidents_of_bot ON incidents (bot, started);

-- @auth_6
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

-- @uptime_6
ALTER TABLE outages ADD COLUMN mailed INTEGER NOT NULL DEFAULT 0;
UPDATE outages SET mailed = 2;

-- @auth_7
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

-- @auth_8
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

-- @auth_9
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

-- @feeds
CREATE TABLE feeds (
    id TEXT PRIMARY KEY,
    slug TEXT NOT NULL UNIQUE,
    title TEXT NOT NULL,
    about TEXT NOT NULL,
    link TEXT NOT NULL,
    shown INTEGER NOT NULL,
    incidents INTEGER NOT NULL,
    created INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
CREATE TABLE posts (
    id TEXT PRIMARY KEY,
    feed TEXT NOT NULL REFERENCES feeds (id) ON DELETE CASCADE,
    title TEXT NOT NULL,
    text TEXT NOT NULL,
    link TEXT NOT NULL,
    at INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
CREATE INDEX posts_of_feed ON posts (feed, at);

-- @journal
CREATE TABLE journal (
    bot TEXT NOT NULL,
    id INTEGER NOT NULL,
    at INTEGER NOT NULL,
    level INTEGER NOT NULL,
    area TEXT NOT NULL,
    text TEXT NOT NULL,
    server TEXT,
    times INTEGER NOT NULL,
    took INTEGER,
    PRIMARY KEY (bot, id)
) STRICT, WITHOUT ROWID;

-- @extras
ALTER TABLE status ADD COLUMN extras TEXT NOT NULL DEFAULT '[]';
ALTER TABLE status ADD COLUMN about TEXT NOT NULL DEFAULT '';

-- @queues
CREATE TABLE queues (
    id TEXT PRIMARY KEY,
    bot TEXT NOT NULL,
    server TEXT NOT NULL,
    name TEXT NOT NULL,
    level TEXT NOT NULL,
    listed INTEGER NOT NULL,
    created INTEGER NOT NULL,
    ends INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

-- @metrics
CREATE TABLE IF NOT EXISTS metric_load (
    process INTEGER NOT NULL,
    step INTEGER NOT NULL,
    at INTEGER NOT NULL,
    samples INTEGER NOT NULL,
    cpu INTEGER NOT NULL,
    cpu_peak INTEGER NOT NULL,
    memory INTEGER NOT NULL,
    total INTEGER NOT NULL,
    PRIMARY KEY (process, step, at)
) STRICT, WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS metric_pings (
    bot TEXT NOT NULL REFERENCES bots (id) ON DELETE CASCADE,
    step INTEGER NOT NULL,
    at INTEGER NOT NULL,
    samples INTEGER NOT NULL,
    sum INTEGER NOT NULL,
    peak INTEGER NOT NULL,
    PRIMARY KEY (bot, step, at)
) STRICT, WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS metric_commands (
    bot TEXT NOT NULL REFERENCES bots (id) ON DELETE CASCADE,
    step INTEGER NOT NULL,
    at INTEGER NOT NULL,
    name TEXT NOT NULL,
    uses INTEGER NOT NULL,
    failed INTEGER NOT NULL,
    took INTEGER NOT NULL,
    PRIMARY KEY (bot, step, at, name)
) STRICT, WITHOUT ROWID;

-- @configs
CREATE TABLE IF NOT EXISTS configs (
    bot TEXT NOT NULL REFERENCES bots (id) ON DELETE CASCADE,
    number INTEGER NOT NULL,
    at INTEGER NOT NULL,
    why TEXT NOT NULL,
    name TEXT NOT NULL,
    modules TEXT NOT NULL,
    rules TEXT NOT NULL,
    PRIMARY KEY (bot, number)
) STRICT;
