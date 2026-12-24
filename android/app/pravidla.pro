# Čtečka kódů vytváří tyhle třídy podle jména. Pravidlo z knihovny jim konstruktor nenechá
# a vydaná verze by po ťuknutí na „Načíst kód“ spadla.
-keep class * implements com.google.firebase.components.ComponentRegistrar { <init>(); }
