import { createHash } from "node:crypto";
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
const windows = process.platform === "win32";
const publicBuild = process.env.DATAHUB_PUBLIC_BUILD === "1";
// 公开包从空目录构建，拒绝混入自用的驱动、旧 Java 类或本机运行时。
if (publicBuild && (existsSync(out) || existsSync(classes)))
  throw Error("公开发行请使用全新的检出目录");
const checksums = {
  "jackson-annotations":
    "2166156094cd146397eb4814bd117cabe3353390dfa894bcc06ce46b15bd428e",
  "jackson-core":
    "2f35b7abbf829c30d1143b58879ec30ad37d6c1fde22469aba14429fb2606b48",
  "jackson-databind":
    "452dcfd2cf381390090b7e14479d294d134320c55c3b744405c2270827a83c03",
  postgresql:
    "9776fca62dfc84f312d5c1aff9791f6f3cf56d518a8eca4a3a8dca7a95ef8881",
};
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
  if (!existsSync(jar)) {
    run(windows ? "curl.exe" : "curl", [
      "--fail",
      "--silent",
      "--show-error",
      "--retry",
      "3",
      "--create-dirs",
      "-o",
      jar,
      "https://repo.maven.apache.org/maven2/" + path.split("\\").join("/"),
    ]);
  }
  if (
    publicBuild &&
    createHash("sha256").update(readFileSync(jar)).digest("hex") !==
      checksums[name]
  )
    throw Error("依赖校验失败 " + name);
  mkdirSync(join(out, folder), { recursive: true });
  copyFileSync(jar, join(out, folder, name + ".jar"));
}
mkdirSync(classes, { recursive: true });
for (const name of ["jackson-annotations", "jackson-core", "jackson-databind"])
  artifact("com.fasterxml.jackson.core", name, "2.18.4", "lib");
if (!publicBuild)
  artifact("com.mysql", "mysql-connector-j", "9.1.0", "drivers/mysql");
artifact("org.postgresql", "postgresql", "42.7.15", "drivers/postgres");
if (!publicBuild)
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
  !existsSync(
    out + (windows ? "/runtime/bin/java.exe" : "/runtime/bin/java"),
  ) ||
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
if (!windows) run("chmod", ["-R", "u+w", out + "/runtime"]);
