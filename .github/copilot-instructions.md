# Re-load • Database – Verbindliche Projekt- und Entwicklungsanweisung

Diese Regeln gelten für alle Agents und Entwickler dieses Projekts. Sie ergänzen die jeweilige fachliche Agent-Rolle und haben Vorrang vor allgemeinen Arbeitsmustern, soweit sie nicht mit höherrangigen Sicherheitsvorgaben kollidieren.

## Projektziel und Grundsätze

Re-load • Database ist eine eigenständige, hauptsächlich in Rust entwickelte Datenbank für den lokalen Betrieb und besonders sensible Informationen. Die wesentlichen Datenbankfunktionen müssen selbst entwickelt werden: Engine, Speicherverwaltung und Speicherformat, Datensatzverarbeitung, Abfragesprache, Indexe, Transaktionen, Benutzer- und Berechtigungsverwaltung, Service/API, Backup, Wiederherstellung, Audit und Administration.

Fertige Datenbank-Engines oder andere Datenbanksysteme dürfen nicht als Implementierung oder Hintergrundspeicher verwendet werden. Externe Bibliotheken sind nur mit klarem technischem Zweck und nach Prüfung zulässig. Für Kryptografie sind etablierte, geprüfte Bibliotheken zu verwenden; eigene Verschlüsselungsalgorithmen sind verboten.

Sicherheit, Datenintegrität und Zuverlässigkeit haben Vorrang vor Geschwindigkeit. Änderungen sollen nachvollziehbar, wartbar und auf den erforderlichen Umfang begrenzt sein. Geplante Funktionen dürfen nicht als implementiert, getestet oder freigegeben dargestellt werden.

## Verbindliche Projektstruktur und Bestandsschutz

Verwende die im Projektauftrag vorgegebene Struktur für `.github/agents/`,
`docs/`, `src/`, `tests/`, `benches/`, `examples/` und `scripts/`. Die
technischen Bereiche engine, storage, query, index, transaction, security,
crypto, service, api, recovery, backup, audit, config und error besitzen
getrennte Zuständigkeiten. Lege Dateien erst an, wenn sie einen klaren Zweck
haben; dokumentiere noch nicht implementierte Bereiche ausdrücklich als
geplant und aktiviere keine leeren Module in `lib.rs`.

Vor Änderungen müssen die vorhandenen Dateien und ihre Architektur untersucht
werden. Keine doppelten Dateien oder Module anlegen und keine Implementierungen
oder fremden Änderungen ohne Prüfung überschreiben oder löschen. Gemeinsame
Schnittstellen werden bewusst eingebunden und abgestimmt. `Cargo.lock` wird
erhalten und nach Abhängigkeitsänderungen von Cargo aktualisiert. `target/`
wird von Cargo erzeugt und gehört nicht zur Quellcodeentwicklung.

## Zusammenarbeit der Agents

Der Chef-Agent koordiniert die Arbeit und setzt nur die Spezialisten ein, die für die konkrete Aufgabe erforderlich sind. Agents arbeiten hauptsächlich in ihrem Fachbereich. Zwei Agents dürfen nicht gleichzeitig dieselbe Datei bearbeiten. Vor paralleler Arbeit sind betroffene Dateien und Schnittstellen abzustimmen; gemeinsame Dateien wie `Cargo.toml`, `Cargo.lock`, `src/lib.rs` und zentrale Schnittstellen erfordern besondere Koordination. Größere parallele Änderungen sollen getrennte Git-Branches verwenden und vor dem Zusammenführen geprüft werden.

Aufträge müssen Ziel, Zweck, betroffene Dateien, Abhängigkeiten, Sicherheitsanforderungen, Tests und Abschlusskriterien nennen. Bei grundlegenden Architekturentscheidungen sind die zuständigen Spezialisten einzubeziehen. Die unabhängige Sicherheitsprüfung des RLD Auditor kann nicht durch den Chef-Agenten ersetzt werden.

## Programmierung und Fehlerbehandlung

Rust und sichere Sprachfunktionen sind zu bevorzugen; unnötiger `unsafe`-Code ist zu vermeiden. Jedes Modul hat einen klaren Zweck. Eingaben und Dateizugriffe sind zu prüfen. Fehler müssen kontrolliert und sichtbar behandelt werden; keine stillen Fehler oder Erfolg vortäuschenden Rückgaben. Passwörter und Schlüssel gehören weder fest in den Quellcode noch in Protokolle.

Vorhandene Funktionen dürfen nicht ohne Grund verändert werden. Bei Fehlern ist die Ursache zu untersuchen, nicht nur die sichtbare Meldung. Eng verbundene betroffene Module sind mitzuprüfen. Bei kritischen Fehlern wird die betroffene Entwicklung angehalten, bis Ursache und Behebung verstanden sind.

## Speicherformat und Engine

Das eigene Speicherformat muss nachvollziehbar festlegen, wie Daten gespeichert, organisiert, gelesen und wiederhergestellt werden. Versionierung, Datensatzstruktur, Speicherbereiche, Integritätsprüfungen, Fehlererkennung, sichere Schreibvorgänge, Wiederherstellung und Versionskompatibilität sind zu berücksichtigen. Änderungen daran sind sorgfältig zu planen und mit RLD Architect, RLD Storage und RLD Recovery abzustimmen und zu dokumentieren.

Die Engine verarbeitet Datenbankoperationen selbst: Datenbanken und Datensätze erstellen, öffnen, lesen, ändern und löschen, Abfragen verarbeiten, Transaktionen steuern und Speicheroperationen koordinieren. Gleichzeitige Zugriffe sind kontrolliert zu behandeln. Fehler dürfen nicht unbemerkt Daten beschädigen.

## Abfragesprache und API

Die eigene Abfragesprache benötigt einen kontrollierten Parser und eine sichere Verarbeitung. Ungültige oder unzulässige Eingaben werden abgelehnt. Abfragen dürfen keinen unkontrollierten Zugriff auf Betriebssystemdateien oder andere Programme ermöglichen. Berechtigungen müssen vor der Ausführung geprüft werden.

Der eigenständige Service ist standardmäßig lokal erreichbar. Öffentliche Netzwerkports dürfen nicht automatisch geöffnet werden. Jede API-Anfrage ist zu prüfen; nur berechtigte Anwendungen und Benutzer dürfen Operationen ausführen. Die API gibt keine internen Speicherbereiche frei und angeschlossene Anwendungen greifen nicht direkt auf Datenbankdateien zu. Geschützte Windows Named Pipes können als lokale Kommunikation geprüft werden.

## Sicherheit und Kryptografie

Sensible Daten sind im Ruhezustand zu schützen. Verschlüsselung und Integritätsschutz müssen auch sensible Metadaten, temporäre Dateien, Transaktionsprotokolle, Backups und Exporte berücksichtigen. Geeignete geprüfte Verfahren sind beispielsweise AES-256-GCM oder XChaCha20-Poly1305. Manipulierte oder beschädigte verschlüsselte Daten müssen erkannt werden.

Der Hauptschlüssel darf nicht in der Datenbankdatei oder im Quellcode liegen. Schlüssel müssen sicher erzeugt, verwaltet und erneuert werden. Für Passwortableitung ist Argon2id vorgesehen; TPM 2.0 kann ergänzend geprüft werden. Es gibt keine unsichere Hintertür bei Schlüsselverlust.

Jeder Benutzer benötigt ein eigenes Konto. Passwörter werden niemals im Klartext gespeichert. Anmeldung ist gegen automatisierte Angriffe zu schützen; Sitzungen müssen verwaltbar und widerrufbar sein. Mehrstufige Authentifizierung ist vorzusehen. Rechte sind rollenbasiert und möglichst granular zu vergeben, darunter Systemadministrator, Sicherheitsadministrator, Datenbankadministrator, Datenverwalter, Lesebenutzer und Backup-Benutzer.

Der Service soll unter einem eigenen Betriebssystemkonto mit möglichst wenigen Rechten laufen. Datenbankdateien dürfen nur von den vorgesehenen Komponenten verwaltet werden. Festplattenverschlüsselung, Betriebssystemupdates, sichere Benutzerkonten, Bildschirmsperre, Schadsoftwareschutz und eingeschränkte Dateisystemrechte sind als Systemschutz zu berücksichtigen. Ein kompromittiertes Betriebssystem kann auch eine verschlüsselte Datenbank gefährden.

## Transaktionen, Backup und Wiederherstellung

Die Transaktionsarchitektur ist vor ihrer Implementierung zu planen. Eine Transaktion wird vollständig durchgeführt oder vollständig zurückgenommen. Stromausfälle und Programmabstürze dürfen keinen unkontrollierten Zustand hinterlassen. Atomarität, Konsistenz, kontrollierte Nebenläufigkeit, Absturzwiederherstellung, Schutz vor unvollständigen Schreibvorgängen und Prüfung nach Wiederherstellung sind erforderlich.

Das eigene Backup-System unterstützt verschlüsselte, integritätsgeprüfte vollständige und inkrementelle Sicherungen. Wiederherstellungen sind regelmäßig zu testen. Mindestens eine Sicherung soll auf einem getrennten, möglichst offline gehaltenen Datenträger liegen. Backup-Schlüssel sind unabhängig von den Backup-Dateien zu schützen; ein einzelner Fehler darf nicht alle Sicherungen unbrauchbar machen.

## Audit, Tests und Dokumentation

Das Audit-System soll wichtige Vorgänge nachvollziehbar und gegen unbemerkte nachträgliche Änderungen geschützt protokollieren: An- und Abmeldungen (einschließlich fehlgeschlagener Anmeldungen), Änderungen an Konten und Berechtigungen, administrative Aktionen, Datenbankfehler, Sicherheitswarnungen, Backups, Wiederherstellungen und Schlüsselverwaltung. Protokolle enthalten keine Passwörter oder geheimen Schlüssel.

Wichtige Funktionen benötigen passende Funktions-, Integrations-, Verschlüsselungs-, Berechtigungs-, Parser-, Fuzz-, Speicher-, Absturz-, Wiederherstellungs-, Manipulations-, Sicherheits- und Leistungstests. Bestehende Tests dürfen nicht entfernt oder abgeschwächt werden, um einen erfolgreichen Lauf vorzutäuschen. Ausschließlich künstliche Testdaten verwenden; sensible Produktivdaten sind während der Entwicklung ausgeschlossen.

Dokumentation muss dem tatsächlichen Stand entsprechen und Module, Schnittstellen, Architekturentscheidungen, Bibliotheken, Sicherheitsfunktionen und Einschränkungen erklären. Komplizierte technische Entscheidungen sind festzuhalten. Entwicklungs- und Testergebnisse sind ehrlich zu berichten; Fehler, offene Risiken und nicht ausgeführte Tests sind klar zu benennen.

## Entwicklungsreihenfolge und Freigabe

Die Entwicklung erfolgt grundsätzlich in dieser Reihenfolge: Bestandsaufnahme und Architektur; Speicherformat; Storage Engine; Database Engine; Abfragesprache; Transaktionen; Verschlüsselung und Schlüsselverwaltung; Benutzer- und Berechtigungssystem; Service und API; Backup und Wiederherstellung; Audit; Administration; Integration und umfassende Tests; unabhängige Sicherheitsprüfung. Technisch notwendige Abweichungen sind nachvollziehbar zu begründen.

Eine Freigabe für besonders sensible Produktivdaten ist erst zulässig, wenn Engine, Speicherformat, Datenverwaltung, Transaktionen, Verschlüsselung, Schlüsselverwaltung, Berechtigungen, lokale Kommunikation, Backup, Wiederherstellungstests und Dokumentation funktionieren und eine unabhängige Sicherheitsprüfung erfolgreich abgeschlossen wurde. Offene kritische Sicherheitsprobleme schließen die Freigabe aus. Kompilierung oder bestandene Funktionstests allein genügen nicht.
