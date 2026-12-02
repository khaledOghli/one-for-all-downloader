plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

android {
    namespace = "dev.oneforall.app"
    compileSdk = 36
    ndkVersion = "27.1.12297006"
    defaultConfig {
        applicationId = "dev.oneforall.app"
        minSdk = 24
        targetSdk = 36
        versionCode = 1
        versionName = "0.1.0"
    }
    // LAME makes the MP3s where ffmpeg cannot run.
    externalNativeBuild { cmake { path = file("src/main/cpp/CMakeLists.txt"); version = "3.22.1" } }
    buildFeatures { compose = true }
    buildTypes {
        release {
            isMinifyEnabled = false
            // Replaced by your own key when you publish; this one only lets it install.
            signingConfig = signingConfigs.getByName("debug")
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
