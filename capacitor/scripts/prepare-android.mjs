// Menyiapkan proyek android hasil `cap add android` supaya bisa dibuild:
// 1. menyalin plugin native ArusBrowserPlugin.java ke paket aplikasi
// 2. mendaftarkan plugin di MainActivity (registerPlugin sebelum super.onCreate)
// 3. mengizinkan http (usesCleartextTraffic) biar situs http lama tetap kebuka
// 4. mengganti ikon launcher dengan ikon Arus bila sudah digenerate
// Dijalankan di CI setelah `npx cap add android` + `npx cap sync android`.
// Idempoten: aman dijalankan berkali-kali.
import { existsSync, mkdirSync, readFileSync, writeFileSync, copyFileSync, readdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const capDir = join(here, "..");
const androidDir = join(capDir, "android");
const pkgPath = join("id", "epep32", "arus", "capacitor");
const javaDir = join(androidDir, "app", "src", "main", "java", pkgPath);

if (!existsSync(androidDir)) {
  console.error("folder android belum ada, jalankan dulu: npx cap add android");
  process.exit(1);
}

// 1. plugin native
mkdirSync(javaDir, { recursive: true });
copyFileSync(join(capDir, "native", "ArusBrowserPlugin.java"),
             join(javaDir, "ArusBrowserPlugin.java"));
console.log("plugin native disalin");

// 2. daftarkan di MainActivity
const mainActivity = join(javaDir, "MainActivity.java");
let main = readFileSync(mainActivity, "utf8");
if (!main.includes("ArusBrowserPlugin")) {
  if (main.includes("super.onCreate")) {
    main = main.replace(/(\s*)super\.onCreate/,
                        "$1registerPlugin(ArusBrowserPlugin.class);$1super.onCreate");
  } else if (/class MainActivity extends BridgeActivity \{/.test(main)) {
    main = main.replace(/class MainActivity extends BridgeActivity \{/,
      "class MainActivity extends BridgeActivity {\n" +
      "    @Override\n" +
      "    public void onCreate(android.os.Bundle savedInstanceState) {\n" +
      "        registerPlugin(ArusBrowserPlugin.class);\n" +
      "        super.onCreate(savedInstanceState);\n" +
      "    }\n");
  } else {
    console.error("MainActivity tidak dikenali, plugin tidak terdaftar");
    process.exit(1);
  }
  writeFileSync(mainActivity, main);
  console.log("plugin didaftarkan di MainActivity");
} else {
  console.log("plugin sudah terdaftar di MainActivity");
}

// 3. cleartext http
const manifestPath = join(androidDir, "app", "src", "main", "AndroidManifest.xml");
let manifest = readFileSync(manifestPath, "utf8");
if (!manifest.includes("usesCleartextTraffic")) {
  manifest = manifest.replace("<application",
    '<application android:usesCleartextTraffic="true"');
  writeFileSync(manifestPath, manifest);
  console.log("usesCleartextTraffic ditambahkan");
}

// 4. ikon launcher (opsional, dari scripts/make_icon.py di root repo)
const iconSrc = join(capDir, "..", "src-tauri", "icons", "icon.png");
if (existsSync(iconSrc)) {
  const resDir = join(androidDir, "app", "src", "main", "res");
  let replaced = 0;
  for (const entry of readdirSync(resDir)) {
    if (!entry.startsWith("mipmap")) continue;
    for (const name of ["ic_launcher.png", "ic_launcher_round.png",
                        "ic_launcher_foreground.png"]) {
      const target = join(resDir, entry, name);
      if (existsSync(target)) { copyFileSync(iconSrc, target); replaced++; }
    }
  }
  console.log("ikon launcher diganti:", replaced, "file");
} else {
  console.log("ikon Arus belum digenerate, ikon bawaan Capacitor dipakai");
}
// 5. update tersedia: tanam nomor build CI ke aset shell, izinkan
// instal apk update, dan daftarkan FileProvider buat membuka apk
// hasil unduhan dari cache aplikasi.
const buildNumber = process.env.GITHUB_RUN_NUMBER || "0";
const shellIndex = join(androidDir, "app", "src", "main", "assets",
                        "public", "index.html");
if (existsSync(shellIndex)) {
  const shell = readFileSync(shellIndex, "utf8");
  if (shell.includes("__ARUS_BUILD__")) {
    writeFileSync(shellIndex, shell.replaceAll("__ARUS_BUILD__", buildNumber));
    console.log("nomor build ditanam:", buildNumber);
  }
}
let manifest2 = readFileSync(manifestPath, "utf8");
if (!manifest2.includes("REQUEST_INSTALL_PACKAGES")) {
  manifest2 = manifest2.replace(
    "<application",
    '<uses-permission android:name="android.permission.REQUEST_INSTALL_PACKAGES" />\n    <application');
  console.log("izin REQUEST_INSTALL_PACKAGES ditambahkan");
}
if (!manifest2.includes(".fileprovider")) {
  manifest2 = manifest2.replace(
    "</application>",
    '        <provider\n' +
    '            android:name="androidx.core.content.FileProvider"\n' +
    '            android:authorities="${applicationId}.fileprovider"\n' +
    '            android:exported="false"\n' +
    '            android:grantUriPermissions="true">\n' +
    '            <meta-data\n' +
    '                android:name="android.support.FILE_PROVIDER_PATHS"\n' +
    '                android:resource="@xml/file_paths" />\n' +
    '        </provider>\n' +
    '    </application>');
  console.log("FileProvider didaftarkan");
}
writeFileSync(manifestPath, manifest2);
const xmlDir = join(androidDir, "app", "src", "main", "res", "xml");
mkdirSync(xmlDir, { recursive: true });
writeFileSync(join(xmlDir, "file_paths.xml"),
  '<?xml version="1.0" encoding="utf-8"?>\n' +
  '<paths>\n    <cache-path name="update" path="." />\n</paths>\n');
console.log("file_paths.xml ditulis");

console.log("prepare-android selesai");
