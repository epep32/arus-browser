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
console.log("prepare-android selesai");
