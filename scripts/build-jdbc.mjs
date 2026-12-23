import { execFileSync } from "node:child_process";
import {
  existsSync,
  copyFileSync,
  mkdirSync,
  rmSync,
  readFileSync,
} from "node:fs";
import { homedir } from "node:os";
import { join, resolve } from "node:path";
import { globSync } from "node:fs";

const out = resolve("src-tauri/resources"),
  classes = resolve("jdbc-service/target/classes");
const repo = process.env.MAVEN_REPO || join(homedir(), ".m2/repository");
const run = (cmd, args) => execFileSync(cmd, args, { stdio: "inherit" });
function artifact(group, name, version, folder) {
  const path = join(
    group.replaceAll(".", "/"),
    name,
    version,
    name + "-" + version + ".jar",
  );
  const jar = join(repo, path);
  if (!existsSync(jar))
    run("mvn", [
      "-q",
      "dependency:get",
      "-Dtransitive=false",
      "-Dartifact=" + [group, name, version].join(":"),
      "-Dmaven.repo.local=" + repo,
    ]);
  mkdirSync(join(out, folder), { recursive: true });
  copyFileSync(jar, join(out, folder, name + ".jar"));
}
mkdirSync(classes, { recursive: true });
for (const name of ["jackson-annotations", "jackson-core", "jackson-databind"])
  artifact("com.fasterxml.jackson.core", name, "2.18.4", "lib");
artifact("com.mysql", "mysql-connector-j", "9.1.0", "drivers/mysql");
artifact("org.postgresql", "postgresql", "42.7.15", "drivers/postgres");
for (const [kind, location] of Object.entries({
  dm: "com/dameng/DmJdbcDriver18/8.1.3.140/DmJdbcDriver18-8.1.3.140.jar",
  kingbase: "cn/com/kingbase/kingbase8/9.0.1/kingbase8-9.0.1.jar",
  gbase8a: "",
  gbase8s: "com/gbasedbt/jdbc/3.6.5.218/jdbc-3.6.5.218.jar",
  gbase8c: "",
})) {
  const folder = join(out, "drivers", kind);
  rmSync(folder, { recursive: true, force: true });
  const file =
    process.env[kind.toUpperCase() + "_JDBC_JAR"] ||
    (location && join(repo, location));
  if (file && existsSync(file)) {
    mkdirSync(folder, { recursive: true });
    copyFileSync(file, join(folder, kind + ".jar"));
  } else console.warn("未配置本地驱动", kind);
}
run("javac", [
  "--release",
  "17",
  "-encoding",
  "UTF-8",
  "-cp",
  out + "/lib/*",
  "-d",
  classes,
  ...globSync("jdbc-service/src/main/java/**/*.java"),
]);
run("jar", [
  "--create",
  "--file",
  out + "/lib/datahub.jar",
  "-C",
  classes,
  ".",
]);
if (
  !existsSync(out + "/runtime/bin/java") ||
  !readFileSync(out + "/runtime/release", "utf8").includes("java.desktop")
) {
  rmSync(out + "/runtime", { recursive: true, force: true });
  run("jlink", [
    "--add-modules",
    "java.base,java.desktop,java.sql.rowset,java.sql,java.naming,java.management,java.security.jgss,java.security.sasl,java.instrument,java.logging,java.net.http,jdk.crypto.ec,jdk.charsets,jdk.unsupported,jdk.localedata",
    "--strip-debug",
    "--no-man-pages",
    "--no-header-files",
    "--output",
    out + "/runtime",
  ]);
}
if (
  !readFileSync(out + "/runtime/release", "utf8").includes('JAVA_VERSION="17.')
)
  throw Error("请使用 JDK 17 构建");
// jlink 随附只读声明文件，Tauri 的增量复制需写入本项目的临时副本。
run("chmod", ["-R", "u+w", out + "/runtime"]);
