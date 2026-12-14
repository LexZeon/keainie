-- SPDX-License-Identifier: MIT
-- SQLite 在底座上要答的（ADR 0241）：建表、插两万行、建索引、改、删、查完整性，再换成 WAL（要共享内存映射和文件锁），
-- 检查点、VACUUM。每一步只打和机器无关的结果（行数、和、文本），真 Windows、Wine、底座该一字不差。
.bail on
.headers off
.mode list
PRAGMA journal_mode=DELETE;
CREATE TABLE t(a INTEGER PRIMARY KEY, b TEXT, c REAL);
WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 20000)
INSERT INTO t(b, c) SELECT printf('row%05d', i), i * 0.5 FROM n;
SELECT 'insert', count(*), sum(c), min(b), max(b) FROM t;
CREATE INDEX tb ON t(b);
SELECT 'index', a FROM t WHERE b = 'row12345';
UPDATE t SET c = c * 2 WHERE a % 3 = 0;
SELECT 'update', total(c) FROM t;
DELETE FROM t WHERE a % 5 = 0;
SELECT 'delete', count(*) FROM t;
SELECT 'integrity', * FROM pragma_integrity_check;
PRAGMA journal_mode=WAL;
WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 5000)
INSERT INTO t(b, c) SELECT printf('wal%05d', i), i FROM n;
SELECT 'wal', count(*), sum(c) FROM t;
PRAGMA wal_checkpoint(TRUNCATE);
PRAGMA journal_mode=DELETE;
VACUUM;
SELECT 'vacuum', count(*) FROM t;
SELECT 'pages', page_count, freelist_count FROM pragma_page_count, pragma_freelist_count;
SELECT 'version', sqlite_version();
