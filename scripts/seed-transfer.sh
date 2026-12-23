#!/bin/bash
# 仅在 Compose 的两个临时测试容器中建带随机后缀的表，不清空任何现存表。
set -eu
id="${DATAHUB_RUN_ID:?}"
[[ "$id" =~ ^r[a-z0-9]{10}$ ]] || exit 2
docker exec -i dev-transfer-mysql sh -c 'MYSQL_PWD="$MYSQL_PASSWORD" exec mysql --default-character-set=utf8mb4 -u transfer_lab transfer_lab' <<SQL
CREATE TABLE dh_src_$id (id INT PRIMARY KEY, label VARCHAR(80), price DECIMAL(10,2)) ENGINE=InnoDB;
CREATE TABLE dh_dst_$id (id INT PRIMARY KEY, label VARCHAR(80), price DECIMAL(10,2)) ENGINE=InnoDB;
CREATE TABLE dh_conflict_$id (id INT PRIMARY KEY, label VARCHAR(80), price DECIMAL(10,2)) ENGINE=InnoDB;
INSERT INTO dh_src_$id WITH RECURSIVE seq(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM seq WHERE n<601)
 SELECT n,IF(n=1,NULL,CONCAT('传输测试-',n)),0.25+n FROM seq;
INSERT INTO dh_conflict_$id VALUES(601,'保留原值',1.00);
SQL
docker exec -i dev-transfer-pg psql -q -v ON_ERROR_STOP=1 -U transfer_lab -d transfer_lab <<SQL
CREATE TABLE dh_dst_$id (label VARCHAR(80), price DECIMAL(10,2), id INT PRIMARY KEY);
CREATE TABLE dh_conflict_$id (id INT PRIMARY KEY, label VARCHAR(80), price DECIMAL(10,2));
INSERT INTO dh_conflict_$id VALUES(601,'保留原值',1.00);
SQL
