#!/bin/bash
# 隔离实例中的随机表，不清空任何已有表或数据。
set -eu
id="${DATAHUB_RUN_ID:?}"
[[ "$id" =~ ^r[a-z0-9]{10}$ ]] || exit 2
docker exec -i dev-transfer-mysql sh -c 'MYSQL_PWD="$MYSQL_PASSWORD" exec mysql --default-character-set=utf8mb4 -u transfer_lab transfer_lab' <<SQL
CREATE TABLE dh_edit_$id (tenant INT, id INT, label VARCHAR(80) COMMENT '商品名称', price DECIMAL(10,2), password VARCHAR(32), PRIMARY KEY (tenant,id)) ENGINE=InnoDB;
INSERT INTO dh_edit_$id VALUES(1,1,'测试',1.23,NULL),(2,1,NULL,2.34,NULL);
CREATE TABLE dh_nokey_$id (label VARCHAR(80)) ENGINE=InnoDB;
SQL
docker exec -i dev-transfer-pg psql -q -v ON_ERROR_STOP=1 -U transfer_lab -d transfer_lab <<SQL
CREATE TABLE dh_edit_$id (tenant INT, id INT, label VARCHAR(80), price DECIMAL(10,2), password VARCHAR(32), PRIMARY KEY (tenant,id));
COMMENT ON COLUMN dh_edit_$id.label IS '商品名称';
INSERT INTO dh_edit_$id VALUES(1,1,'测试',1.23,NULL),(2,1,NULL,2.34,NULL);
CREATE TABLE dh_nokey_$id (label VARCHAR(80));
SQL
docker exec -i dev-transfer-mysql sh -c 'MYSQL_PWD="$MYSQL_PASSWORD" exec mysql --default-character-set=utf8mb4 -u transfer_lab transfer_lab' <<SQL
CREATE TABLE dh_new_$id (id INT AUTO_INCREMENT PRIMARY KEY, label VARCHAR(80) NOT NULL UNIQUE, note VARCHAR(50) DEFAULT '默认', price DECIMAL(10,2), created_at DATETIME(6) DEFAULT CURRENT_TIMESTAMP(6)) ENGINE=InnoDB;
SQL
docker exec -i dev-transfer-pg psql -q -v ON_ERROR_STOP=1 -U transfer_lab -d transfer_lab <<SQL
CREATE TABLE dh_new_$id (id INT GENERATED ALWAYS AS IDENTITY PRIMARY KEY, label VARCHAR(80) NOT NULL UNIQUE, note VARCHAR(50) DEFAULT '默认', price DECIMAL(10,2), created_at TIMESTAMP(6) DEFAULT CURRENT_TIMESTAMP);
SQL
docker exec -i dev-transfer-mysql sh -c 'MYSQL_PWD="$MYSQL_PASSWORD" exec mysql --default-character-set=utf8mb4 -u transfer_lab transfer_lab' <<SQL
CREATE TABLE dh_parent_$id (id INT PRIMARY KEY) ENGINE=InnoDB;
CREATE TABLE dh_child_$id (id INT PRIMARY KEY, FOREIGN KEY(id) REFERENCES dh_parent_$id(id) ON DELETE CASCADE) ENGINE=InnoDB;
INSERT INTO dh_parent_$id VALUES(1);
SQL
docker exec -i dev-transfer-pg psql -q -v ON_ERROR_STOP=1 -U transfer_lab -d transfer_lab <<SQL
CREATE TABLE dh_parent_$id (id INT PRIMARY KEY);
CREATE TABLE dh_child_$id (id INT PRIMARY KEY REFERENCES dh_parent_$id(id) ON DELETE CASCADE);
INSERT INTO dh_parent_$id VALUES(1);
SQL
docker exec -i dev-transfer-mysql sh -c 'MYSQL_PWD="$MYSQL_PASSWORD" exec mysql --default-character-set=utf8mb4 -u transfer_lab transfer_lab' <<SQL
CREATE TABLE dh_base_$id (tenant INT NOT NULL,id INT NOT NULL) ENGINE=InnoDB;
SQL
docker exec -i dev-transfer-pg psql -q -v ON_ERROR_STOP=1 -U transfer_lab -d transfer_lab <<SQL
CREATE TABLE dh_base_$id (tenant INT NOT NULL,id INT NOT NULL);
SQL
