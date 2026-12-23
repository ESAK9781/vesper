plugins {
    id("com.android.application")
}

// The version is the one in Cargo.toml: 1.2.3 becomes version code 1002003.
val cargoVersion = providers.fileContents(rootProject.layout.projectDirectory.file("../Cargo.toml")).asText
    .map { Regex("""(?m)^version = "(\d+\.\d+\.\d+)"""").find(it)!!.groupValues[1] }
val version = providers.gradleProperty("vesperVersion").orElse(cargoVersion).get()

android {
    namespace = "dev.elislab.vesper"
    compileSdk = 37

    defaultConfig {
        applicationId = "dev.elislab.vesper"
        minSdk = 26
        targetSdk = 37
        versionName = version
        versionCode = version.split(".").fold(0) { code, part -> code * 1000 + part.toInt() }
        buildConfigField(
            "String", "RELEASES",
            "\"${providers.gradleProperty("vesperReleases").orElse("https://api.github.com/repos/ESAK9781/vesper/releases/latest").get()}\"",
        )
    }
    buildFeatures {
        buildConfig = true
    }
    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"))
            // Signed afterwards, by scripts/sign_android.sh.
        }
    }
    // The web build, put there by scripts/build_android.sh.
    sourceSets["main"].assets.directories.add("build/web")
    lint {
        warningsAsErrors = true
        // Newer versions of things turn up without anybody changing anything.
        disable += listOf("GradleDependency", "NewerVersionAvailable", "AndroidGradlePluginVersion", "OldTargetApi")
        // The icon is not found without the "-v26" that lint finds needless.
        disable += "ObsoleteSdkInt"
    }
}

dependencies {
    implementation("androidx.activity:activity:1.13.1")
    implementation("androidx.core:core:1.20.0")
    implementation("androidx.webkit:webkit:1.18.0")
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.json:json:20250517")
}
