plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

val play = findProperty("play") != null
// The Play upload key lives outside the repository (see docs/STORES.md).
val uploadKey: Map<String, String> = file("${System.getProperty("user.home")}/.oneforall/android-upload.properties")
    .takeIf { play && it.exists() }?.readLines().orEmpty()
    .filter { "=" in it }.associate { it.substringBefore("=") to it.substringAfter("=") }

android {
    namespace = "dev.oneforall.app"
    compileSdk = 36
    ndkVersion = "27.1.12297006"
    defaultConfig {
        applicationId = "dev.oneforall.app"
        minSdk = 24
        targetSdk = 36
        // One version for every system, in VERSION at the top of the repository. 1.2.3 is
        // number 10203, so each release installs over the one before.
        val release = rootProject.file("../../VERSION").readText().trim()
        versionName = release
        versionCode = release.split('.').map { it.toInt() }.let { (it.getOrElse(0) { 0 } * 100 + it.getOrElse(1) { 0 }) * 100 + it.getOrElse(2) { 0 } }
        // -Pplay builds the Google Play version: Play does not allow an app to fetch new code
        // itself, so its engine is updated with each app update instead of once a day.
        buildConfigField("boolean", "PLAY", "${play}")
    }
    signingConfigs {
        if (uploadKey.isNotEmpty()) create("upload") {
            storeFile = file(uploadKey.getValue("storeFile")); storePassword = uploadKey.getValue("storePassword")
            keyAlias = uploadKey.getValue("keyAlias"); keyPassword = uploadKey.getValue("keyPassword")
        }
    }
    // LAME makes the MP3s where ffmpeg cannot run.
    externalNativeBuild { cmake { path = file("src/main/cpp/CMakeLists.txt"); version = "3.22.1" } }
    buildFeatures { compose = true; buildConfig = true }
    buildTypes {
        release {
            isMinifyEnabled = false
            // The APK on the website keeps the key it was first signed with, so updates install
            // over it; the Play version is signed with the upload key.
            signingConfig = signingConfigs.findByName("upload") ?: signingConfigs.getByName("debug")
        }
    }
    // One file per kind of phone, so nobody downloads engines for the others.
    splits { abi { isEnable = true; reset(); include("arm64-v8a", "armeabi-v7a", "x86_64"); isUniversalApk = false } }
    // The engine is started as a program, so it has to exist as a file.
    packaging {
        jniLibs {
            useLegacyPackaging = true
            // The engine comes ready-made, partly as archives, and stays as it is.
            keepDebugSymbols += listOf("**/libpython*.so", "**/libffmpeg*.so", "**/libffprobe.so", "**/libqjs.so")
        }
    }
    lint { checkReleaseBuilds = false }
}

dependencies {
    implementation("io.github.junkfood02.youtubedl-android:library:0.18.1")
    implementation("io.github.junkfood02.youtubedl-android:ffmpeg:0.18.1")
    implementation(platform("androidx.compose:compose-bom:2025.09.00"))
    implementation("androidx.compose.material3:material3")
    implementation("androidx.activity:activity-compose:1.11.0")
    implementation("androidx.documentfile:documentfile:1.1.0")
    // Android's own launch screen, the same on every version.
    implementation("androidx.core:core-splashscreen:1.0.1")
    // Google's player: speed, picture in picture, every format Android plays.
    implementation("androidx.media3:media3-exoplayer:1.8.0")
    implementation("androidx.media3:media3-ui:1.8.0")
    testImplementation("junit:junit:4.13.2")
}
