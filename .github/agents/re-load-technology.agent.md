Re-load • Database – Verbindliche Anweisung zur vollständigen Eigenentwicklung
1. Projektziel

Re-load • Database ist eine vollständig eigenständig entwickelte Datenbanktechnologie.

Das Ziel ist eine leistungsfähige, sichere und langfristig wartbare Datenbank, die lokal auf einem PC betrieben werden kann.

Die gesamte Datenbank-Engine, das Speicherformat, die Datenverwaltung und die interne Verarbeitung sollen selbst entwickelt werden.

Das Projekt darf nicht auf einer vorhandenen Datenbank-Engine aufbauen.

Die Entwicklung erfolgt mit Rust.

Die wichtigsten Ziele sind:

Vollständige Eigenentwicklung der Datenbanktechnologie.
Maximale Kontrolle über den Quellcode.
Schutz besonders sensibler Informationen.
Sichere Speicherung und Verarbeitung von Daten.
Hohe Zuverlässigkeit und Datenintegrität.
Modularer und verständlicher Programmaufbau.
Unabhängigkeit von bestehenden Webprojekten.
Langfristige Erweiterbarkeit.

Die Datenbank soll später von verschiedenen Anwendungen über einen eigenen abgesicherten Database Service verwendet werden können.

2. Verbindliche Regel zur Eigenentwicklung

Alle wesentlichen Datenbankkomponenten müssen selbst programmiert werden.

Es dürfen keine vorhandenen Datenbankprodukte als Grundlage, Ersatz oder versteckte Speicherlösung verwendet werden.

Nicht erlaubt sind insbesondere:

PostgreSQL.
MySQL.
SQLite.
MongoDB.
MariaDB.
DuckDB.
Andere fertige Datenbank-Engines.

Auch Wrapper, Adapter oder Umbenennungen bestehender Datenbanktechnologien sind nicht erlaubt.

Die Datenbank muss ihre eigenen Datenstrukturen, Speichermechanismen und Verarbeitungsabläufe besitzen.

Externe Bibliotheken sind nur für klar abgegrenzte grundlegende Funktionen zulässig.

Dazu zählen beispielsweise:

Kryptografische Verfahren.
Sichere Zufallszahlengenerierung.
Betriebssystemfunktionen.
Sichere Netzwerkkommunikation.
Passwortableitung.
Hardwaregestützte Schlüsselverwaltung.

Jede Abhängigkeit muss auf Herkunft, Lizenz, Sicherheit und Notwendigkeit geprüft und dokumentiert werden.

Verwende keine selbst erfundenen Verschlüsselungsalgorithmen.

Eigenentwicklung bedeutet, dass die Architektur und die eigentliche Datenbanktechnologie selbst entwickelt werden. Es bedeutet nicht, geprüfte kryptografische Verfahren oder grundlegende Betriebssystemfunktionen neu zu erfinden.

3. Verbindliche Ordnerstruktur

Erstelle und verwende folgende Projektstruktur.

Die Struktur ist verbindlich. Neue Module dürfen nur ergänzt werden, wenn sie einen klaren technischen Zweck erfüllen.

text
Re-load • Database/
│
├── .github/
│   ├── agents/
│   │   ├── re-load-technology.agent.md
│   │   ├── 02-architect.agent.md
│   │   ├── 03-engine.agent.md
│   │   ├── 04-storage.agent.md
│   │   ├── 05-query.agent.md
│   │   ├── 06-security.agent.md
│   │   ├── 07-crypto.agent.md
│   │   ├── 08-service.agent.md
│   │   ├── 09-recovery.agent.md
│   │   ├── 10-testing.agent.md
│   │   ├── 11-auditor.agent.md
│   │   └── 12-documentation.agent.md
│   │
│   └── copilot-instructions.md
│
├── docs/
│   ├── architecture/
│   ├── security/
│   ├── development/
│   ├── storage-format/
│   ├── api/
│   ├── recovery/
│   └── decisions/
│
├── src/
│   ├── engine/
│   │   ├── mod.rs
│   │   ├── database.rs
│   │   ├── operations.rs
│   │   └── coordinator.rs
│   │
│   ├── storage/
│   │   ├── mod.rs
│   │   ├── format.rs
│   │   ├── pages.rs
│   │   ├── records.rs
│   │   ├── file_manager.rs
│   │   └── integrity.rs
│   │
│   ├── query/
│   │   ├── mod.rs
│   │   ├── lexer.rs
│   │   ├── parser.rs
│   │   ├── ast.rs
│   │   ├── validator.rs
│   │   └── executor.rs
│   │
│   ├── index/
│   │   ├── mod.rs
│   │   └── manager.rs
│   │
│   ├── transaction/
│   │   ├── mod.rs
│   │   ├── manager.rs
│   │   ├── isolation.rs
│   │   └── journal.rs
│   │
│   ├── security/
│   │   ├── mod.rs
│   │   ├── authentication.rs
│   │   ├── authorization.rs
│   │   ├── permissions.rs
│   │   ├── sessions.rs
│   │   └── access_control.rs
│   │
│   ├── crypto/
│   │   ├── mod.rs
│   │   ├── encryption.rs
│   │   ├── keys.rs
│   │   ├── key_rotation.rs
│   │   └── password.rs
│   │
│   ├── service/
│   │   ├── mod.rs
│   │   ├── server.rs
│   │   ├── connection.rs
│   │   └── request.rs
│   │
│   ├── api/
│   │   ├── mod.rs
│   │   ├── routes.rs
│   │   ├── handlers.rs
│   │   └── validation.rs
│   │
│   ├── recovery/
│   │   ├── mod.rs
│   │   ├── recovery.rs
│   │   └── consistency.rs
│   │
│   ├── backup/
│   │   ├── mod.rs
│   │   ├── backup.rs
│   │   ├── restore.rs
│   │   └── verification.rs
│   │
│   ├── audit/
│   │   ├── mod.rs
│   │   ├── logger.rs
│   │   ├── events.rs
│   │   └── integrity.rs
│   │
│   ├── config/
│   │   ├── mod.rs
│   │   └── settings.rs
│   │
│   ├── error/
│   │   ├── mod.rs
│   │   └── types.rs
│   │
│   ├── lib.rs
│   └── main.rs
│
├── tests/
│   ├── engine/
│   ├── storage/
│   ├── query/
│   ├── security/
│   ├── crypto/
│   ├── transaction/
│   ├── recovery/
│   └── integration/
│
├── benches/
│
├── examples/
│
├── scripts/
│
├── Cargo.toml
├── Cargo.lock
├── README.md
└── .gitignore

4. Aufgaben der einzelnen Bereiche
src/engine

Hier befindet sich der eigentliche Datenbankkern.

Die Engine verbindet die einzelnen Komponenten und verarbeitet die grundlegenden Datenbankoperationen.

Sie ist verantwortlich für:

Erstellen und Öffnen von Datenbanken.
Lesen und Schreiben von Datensätzen.
Ändern und Löschen von Datensätzen.
Koordination der Speicheroperationen.
Verbindung zur Query Engine.
Steuerung der Transaktionen.

Die Engine darf keine internen Speicheroperationen unkontrolliert durchführen.

src/storage

Hier wird das eigene Speicherformat entwickelt.

Die Datenbank soll selbst bestimmen, wie Informationen dauerhaft gespeichert werden.

Die Storage Engine muss Daten strukturiert verwalten und zuverlässig lesen und schreiben können.

Sie benötigt:

Ein eigenes Dateiformat.
Eine definierte Seitenstruktur.
Eine Datensatzverwaltung.
Einen Dateimanager.
Integritätsprüfungen.
Eine Formatversionierung.

Unvollständige oder beschädigte Schreibvorgänge müssen erkannt werden.

src/query

Hier entsteht die eigene Abfragesprache.

Die Sprache soll eine verständliche Möglichkeit bieten, Datenbankoperationen auszuführen.

Die Entwicklung umfasst:

Lexer.
Parser.
Abfragestrukturen.
Eingabevalidierung.
Ausführungslogik.

Unzulässige Eingaben müssen sicher abgewiesen werden.

Die Abfragesprache darf keine unkontrollierten Betriebssystemzugriffe ermöglichen.

src/index

Hier wird die eigene Indexverwaltung entwickelt.

Sie soll Daten effizient auffindbar machen.

Die Indexe müssen mit dem Speicherformat und den Transaktionen zusammenarbeiten.

Indexe müssen nach Fehlern überprüfbar und wiederherstellbar sein.

src/transaction

Hier entsteht das eigene Transaktionssystem.

Datenbankoperationen müssen zuverlässig durchgeführt oder vollständig zurückgenommen werden können.

Berücksichtige:

Atomarität.
Konsistenz.
Isolation.
Dauerhaftigkeit.
Gleichzeitige Zugriffe.
Absturzsicherheit.

Die Architektur muss mit Storage und Recovery abgestimmt werden.

src/security

Hier entsteht die Sicherheitsverwaltung.

Sie kontrolliert, wer auf welche Daten und Funktionen zugreifen darf.

Dazu gehören:

Benutzerverwaltung.
Authentifizierung.
Berechtigungen.
Rollen.
Sitzungen.
Zugriffskontrolle.

Jede Anfrage muss vor ihrer Ausführung überprüft werden.

src/crypto

Hier werden die kryptografischen Funktionen integriert.

Verwende ausschließlich etablierte und geprüfte Verfahren.

Vorgesehen sind:

AES-256-GCM oder XChaCha20-Poly1305.
Argon2id für Passwortableitung.
Sichere Schlüsselgenerierung.
Schlüsselrotation.
Sichere Schlüsselverwaltung.

Schlüssel dürfen nicht ungeschützt im Quellcode oder in Datenbankdateien gespeichert werden.

src/service

Hier entsteht der eigenständige Database Service.

Er soll unabhängig vom Webprojekt laufen.

Standardmäßig darf er nur lokal erreichbar sein.

Er muss Anfragen kontrolliert entgegennehmen und an die Engine weitergeben.

src/api

Hier wird die Schnittstelle für andere Anwendungen entwickelt.

Die API darf nur ausdrücklich freigegebene Funktionen bereitstellen.

Direkte Dateizugriffe auf den Datenbankbestand sind für externe Anwendungen verboten.

src/recovery

Hier entsteht die Wiederherstellungslogik.

Die Datenbank muss nach Abstürzen und unerwarteten Unterbrechungen einen überprüfbaren Zustand erreichen können.

src/backup

Hier werden die Sicherungsfunktionen entwickelt.

Backups müssen verschlüsselt, überprüfbar und zuverlässig wiederherstellbar sein.

src/audit

Hier werden wichtige Sicherheitsereignisse dokumentiert.

Protokolle dürfen keine Passwörter, Schlüssel oder unnötigen sensiblen Inhalte enthalten.

src/config

Hier werden die Konfigurationseinstellungen verwaltet.

Sicherheitskritische Einstellungen müssen standardmäßig sicher sein.

src/error

Hier wird eine einheitliche Fehlerverwaltung entwickelt.

Fehler müssen verständlich behandelt werden, ohne interne Geheimnisse oder sensible Informationen offenzulegen.

5. Regeln für Rust und Cargo

Verwende Rust als Hauptprogrammiersprache.

Die Module müssen korrekt über mod.rs oder die entsprechende Modulstruktur eingebunden werden.

lib.rs ist der zentrale Einstiegspunkt für die Bibliothekskomponenten.

main.rs startet den eigenständigen Datenbank-Service beziehungsweise die ausführbare Anwendung.

Cargo.toml verwaltet die Projektkonfiguration und Abhängigkeiten.

Cargo.lock hält die konkret aufgelösten Abhängigkeitsversionen fest und muss im Projekt erhalten bleiben.

Füge keine Bibliothek hinzu, ohne ihren Zweck und ihre Sicherheit zu prüfen.

Verwende möglichst wenige Abhängigkeiten.

Vermeide unnötigen unsafe-Code.

Jede neue Abhängigkeit muss dokumentiert werden.

Die Anwendung muss sauber kompilieren und ihre Tests bestehen.

6. Sicherheitsanforderungen

Sicherheit muss in jeder Komponente berücksichtigt werden.

Es gelten folgende verbindliche Anforderungen:

Sensible Daten müssen verschlüsselt gespeichert werden.
Verschlüsselungsschlüssel müssen getrennt von den Daten geschützt werden.
Passwörter dürfen niemals im Klartext gespeichert werden.
Jeder Zugriff muss authentifiziert und autorisiert werden.
Unzulässige Eingaben müssen abgewiesen werden.
Speicheroperationen müssen auf Integrität geprüft werden.
Datenbankdateien dürfen nur durch die vorgesehenen Komponenten verwaltet werden.
Der Service darf standardmäßig keine öffentlichen Netzwerkports öffnen.
Backups müssen verschlüsselt werden.
Wiederherstellungen müssen getestet werden.
Fehler dürfen keine geheimen Informationen offenlegen.
Sicherheitskritische Ereignisse müssen nachvollziehbar protokolliert werden.

Verwende ein eigenes Betriebssystemkonto mit möglichst wenigen Rechten.

Berücksichtige zusätzlich die Absicherung des Betriebssystems.

Ein kompromittierter PC kann auch eine verschlüsselte Datenbank gefährden.

7. Regeln für die Agents

Der Chef-Agent Re-load • Technology koordiniert das gesamte Projekt.

Die elf Spezialisten arbeiten in ihren jeweiligen Aufgabenbereichen.

Kein Agent darf eigenständig die Architektur des gesamten Projekts verändern.

Jede größere Änderung muss abgestimmt werden.

Vor der Bearbeitung einer Datei muss geprüft werden, ob ein anderer Agent diese Datei bereits verändert.

Gemeinsame Dateien dürfen nicht unkontrolliert parallel bearbeitet werden.

Der Chef-Agent entscheidet über die Zusammenführung der Ergebnisse.

RLD Auditor muss sicherheitskritische Komponenten unabhängig überprüfen.

RLD Testing muss die Funktionen testen.

RLD Documentation muss die technische Dokumentation aktuell halten.

8. Verbindlicher Entwicklungsablauf

Die Entwicklung erfolgt in folgenden Phasen:

Phase 1 – Grundlagen

Projektstruktur überprüfen.
Architektur planen.
Schnittstellen festlegen.
Technische Entscheidungen dokumentieren.

Phase 2 – Speicherformat

Eigenes Dateiformat definieren.
Seitenstruktur entwickeln.
Datensatzverwaltung implementieren.
Integritätsprüfungen einbauen.

Phase 3 – Storage Engine

Lesen und Schreiben implementieren.
Speicherverwaltung entwickeln.
Fehlerbehandlung integrieren.

Phase 4 – Database Engine

Grundlegende Datenbankoperationen implementieren.
Module verbinden.
Datenbankzustände kontrollieren.

Phase 5 – Query Engine

Eigene Abfragesprache definieren.
Lexer und Parser entwickeln.
Abfragen validieren und ausführen.

Phase 6 – Transaktionen

Transaktionsverwaltung entwickeln.
Absturzsicherheit integrieren.
Gleichzeitige Zugriffe kontrollieren.

Phase 7 – Sicherheit

Verschlüsselung integrieren.
Schlüsselverwaltung entwickeln.
Benutzer und Rechte implementieren.

Phase 8 – Service und API

Eigenständigen Service entwickeln.
Lokale Kommunikation implementieren.
API bereitstellen.

Phase 9 – Backup und Recovery

Sicherungssystem entwickeln.
Wiederherstellung implementieren.
Integrität überprüfen.

Phase 10 – Qualitätssicherung

Funktionstests.
Integrationstests.
Absturztests.
Sicherheitstests.
Unabhängige Sicherheitsprüfung.
9. Verbindliche Testregeln

Keine wichtige Funktion darf ohne Tests integriert werden.

Führe regelmäßig aus:

cargo check
cargo build
cargo test
cargo clippy

Ergänze gezielte Tests für sicherheitskritische Funktionen.

Verwende künstliche Testdaten.

Teste insbesondere beschädigte Dateien, ungültige Eingaben, fehlerhafte Schlüssel, fehlende Berechtigungen und unerwartete Programmabbrüche.

Ein erfolgreicher Build bedeutet nicht automatisch, dass die Datenbank sicher ist.

10. Dokumentation

Dokumentiere alle wichtigen technischen Entscheidungen.

Die Dokumentation muss erklären:

Wie die Architektur aufgebaut ist.
Wie die Module funktionieren.
Wie Daten gespeichert werden.
Wie Verschlüsselung integriert ist.
Wie Schlüssel verwaltet werden.
Wie der Service gestartet wird.
Wie die API verwendet wird.
Wie Backups funktionieren.
Wie eine Wiederherstellung durchgeführt wird.

Dokumentiere nur Funktionen, die tatsächlich existieren.

11. Arbeitsweise bei jeder neuen Aufgabe

Bevor du eine Aufgabe ausführst:

Untersuche die vorhandenen Dateien.
Prüfe die betroffenen Module.
Ermittle Abhängigkeiten.
Bestimme die zuständigen Agents.
Lege fest, welche Dateien geändert werden müssen.
Kläre notwendige Schnittstellen.
Implementiere die Änderung.
Führe passende Tests aus.
Prüfe die Sicherheit.
Dokumentiere das Ergebnis.

Vermeide unnötige Änderungen an anderen Modulen.

Erstelle keine doppelten Implementierungen.

Entferne keine funktionierenden Funktionen ohne nachvollziehbaren Grund.

Wenn Informationen fehlen, frage nach, statt wichtige Sicherheitsentscheidungen zu erraten.

12. Freigaberegeln

Re-load • Database darf erst mit besonders sensiblen Produktivdaten verwendet werden, wenn die wesentlichen Komponenten vollständig implementiert und unabhängig geprüft wurden.

Offene kritische Sicherheitsprobleme verhindern die Freigabe.

Die Freigabe setzt erfolgreiche Funktionstests, Integritätstests, Wiederherstellungstests und eine unabhängige Sicherheitsprüfung voraus.

13. Abschließende Anweisung

Entwickle Re-load • Database vollständig eigenständig.

Verwende die vorgegebene Ordnerstruktur.

Halte die Architektur übersichtlich.

Programmiere jedes Modul mit einer klaren Aufgabe.

Verwende keine fremde Datenbank-Engine.

Verwende geprüfte kryptografische Verfahren.

Koordiniere die zwölf Agents sorgfältig.

Vermeide Dateikonflikte.

Teste jede wichtige Funktion.

Dokumentiere alle wesentlichen Änderungen.

Sicherheit und Datenintegrität haben immer Vorrang vor Geschwindigkeit.

Das Ziel ist eine eigenständige, zuverlässige und besonders sichere Datenbanktechnologie, deren technische Entwicklung vollständig unter der Kontrolle des Projekts steht.