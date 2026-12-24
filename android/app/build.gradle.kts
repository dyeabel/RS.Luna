plugins {
    id("com.android.application")
}

android {
    namespace = "io.github.dyeabel.jarvis"
    compileSdk = 37
    buildToolsVersion = "36.0.0"

    defaultConfig {
        // Po prvním nahrání do Google Play už jméno změnit nejde.
        applicationId = "io.github.dyeabel.jarvis"
        minSdk = 30
        // Od verze 37 potřebuje domácí síť zvláštní povolení ACCESS_LOCAL_NETWORK.
        targetSdk = 36
        // Google Play chce u každého nahrání vyšší číslo.
        versionCode = (System.getenv("JARVIS_VERZE") ?: "1").toInt()
        versionName = "1.0.$versionCode"
    }
    buildFeatures {
        buildConfig = true
    }
    buildTypes {
        // Zkouška v emulátoru umí spárovat jen ladicí verzi, takhle projde i zmenšený kód.
        debug {
            isMinifyEnabled = System.getenv("JARVIS_ZMENSIT") != null
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "pravidla.pro")
        }
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "pravidla.pro")
        }
    }
    lint {
        warningsAsErrors = true
        // Aplikace je jen česky a verze knihoven hlídá člověk.
        disable += setOf("SetTextI18n", "UseKtx", "GradleDependency", "AndroidGradlePluginVersion", "OldTargetApi", "NewerVersionAvailable")
    }
}

dependencies {
    // Čtečka QR kódů ze služeb Google Play. Aplikace díky ní nepotřebuje povolení ke kameře.
    implementation("com.google.android.gms:play-services-code-scanner:16.1.0")
    testImplementation("junit:junit:4.13.2")
}
