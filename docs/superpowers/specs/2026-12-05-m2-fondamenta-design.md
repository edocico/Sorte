# M2, sotto-progetto 1: Fondamenta (correzioni di M1 e infrastruttura dell'app)

Data: 2026-12-05. Ramo: `m2-foundations`. Fonte: la mappa delle lacune `docs/superpowers/research/2026-12-05-m2-gap-map.md` (sezioni "M1 defects confirmed by hand", "Proposed sub-projects" punto 1, "Cross-cutting constraints"). Piano di esecuzione: `docs/superpowers/plans/2026-12-05-m2-foundations.md`.

Il proprietario ha scelto di cominciare M2 da questo sotto-progetto e ha chiesto di procedere in autonomia. Le decisioni marcate **(scelta mia)** sono state prese senza di lui: ciascuna dice come tornare indietro.

## Perché

M2 (la "v1" di `docs/design.md`) aggiunge l'editor delle voci, gli strumenti per le liste, la modalità testo e l'import/export, i risultati, i temi, i suoni personalizzati e le immagini. Quasi tutto passa da quattro punti che oggi sono fragili:

- la tastiera, che all'avvio non arriva a nessuno;
- i modelli Slint, ricostruiti a ogni modifica e indirizzati per posizione;
- gli errori di I/O, che si perdono in silenzio;
- i testi costruiti in Rust con un flag `en`.

Inoltre alcuni difetti di M1 verranno ricontrollati dal cancello di parità di M2: il suono di partenza non suona mai, un incolla multi-riga crea una sola voce, un `settings.json` danneggiato chiude l'app, e due colori della tavolozza hanno etichette sotto 4,5:1. Questo sotto-progetto li corregge e posa l'infrastruttura comune prima delle funzioni nuove.

## Cosa cambia per chi usa l'app

- Spazio, Ctrl+Invio e F12 funzionano subito all'avvio. Tornano a funzionare quando si chiude il risultato, le Liste, le Preferenze, le Informazioni o il menu, e dopo un clic sulla scena. Spazio scrive uno spazio nei campi di testo.
- Incollare più righe nel campo di aggiunta crea una voce per riga, in un solo passo di annullamento. Maiusc+Invio va a capo, Invio aggiunge.
- Il suono di partenza si sente. Uno stop manuale non perde i primi tick della frenata.
- Con "Sistema", tema e lingua seguono il sistema operativo. Il tema lo segue anche mentre l'app è aperta, su Windows, macOS e Linux. Ogni testo visibile cambia lingua insieme al resto.
- Trascinare un cursore produce un solo passo di annullamento.
- Modificare una lista non rilegge più tutti i file delle liste.
- Un file di impostazioni o una lista danneggiati non fermano l'avvio: vengono messi da parte e un avviso lo dice. Un salvataggio che fallisce si vede.
- Le etichette della ruota raggiungono almeno 4,5:1 su qualunque colore.
- F12 mostra anche i tick audio arrivati in ritardo, gli errori di limite delle voci e l'anticipo audio in uso.

## Obiettivi, non obiettivi, anti-obiettivi

Obiettivi: i punti sopra, ciascuno coperto da test automatici dove si può. Il resto va nella lista di controlli manuali per il proprietario.

Non obiettivi, perché appartengono ad altri sotto-progetti:

- le funzioni nuove di M2: pesi, colori ed etichette nell'editor, strumenti lista, modalità testo, import/export, temi, coriandoli, suoni e immagini;
- il cambio della cartella dati (sotto-progetto 8);
- un esecutore generale di lavori di I/O. Qui serve solo il canale con cui l'I/O riferisce alla UI, e gli import lo riuseranno;
- il tema della barra del titolo nativa;
- seguire un cambio di lingua del sistema operativo con l'app aperta;
- qualunque modifica al formato delle liste: lo schema resta 1.

Anti-obiettivi, cioè ciò che renderebbe il lavoro un fallimento anche se funziona:

- sovrascrivere in silenzio un file dell'utente;
- far dipendere core, store o UI dalla ruota. Il banner "servono almeno 2 voci" deve leggere il minimo dal picker;
- aggiungere stringhe inglesi costruite in Rust;
- toccare l'equità del sorteggio;
- rendere `render` dipendente da altro che t.

## Vincoli

Valgono gli invarianti di `CLAUDE.md`, in particolare questi:

- ogni modifica a voci e impostazioni della lista passa da annulla/ripeti;
- testi con `@tr` e traduzione italiana;
- design token;
- thread della UI separato da quello dell'I/O;
- scritture atomiche;
- nessuna connessione di rete.

Non entrano crate nuovi nel `Cargo.lock`. Le tre dipendenze dirette nuove ci sono già, tirate da Slint:

- `i-slint-backend-testing 1.19.1`, solo in sviluppo, bloccato con `=` e da aggiornare insieme a Slint;
- `rspolib 0.1.2`, solo in sviluppo;
- `sys-locale 0.3.2`.

`cargo deny check` deve restare verde.

## Approcci considerati

1. **Un piano unico, compiti in sequenza** (scelto, scelta mia). Prima l'infrastruttura condivisa: un banco di prova Slint senza finestra, la superficie degli avvisi, il percorso del testo localizzato e le righe indirizzate per `EntryId`. Poi le correzioni che la usano. Ogni compito è scritto test-first e passa da una revisione indipendente. La sequenza è obbligata perché quasi tutti toccano `controller.rs`, `main.rs` e `main.slint`.
2. **Solo le toppe visibili adesso**, cioè `forward-focus`, `w0 = now + anticipo` e un `unwrap_or_default` sulle impostazioni, rimandando l'infrastruttura a quando serve. Costa meno oggi, ma ognuno dei sotto-progetti 2-10 rifarebbe da capo controller e interfaccia, e il cancello di parità ricontrollerebbe delle toppe.
3. **Prima separare `sorte-app` in libreria e binario**, per testare l'interfaccia da test di integrazione. È più pulito, ma è un refactoring grosso senza effetto visibile. Un modulo `#[cfg(test)] mod ui_tests` dentro il binario basta: il backend di test di Slint crea `MainWindow` senza GPU né display.

## Decisioni per area

### Tastiera e focus

- La finestra inoltra il focus al `FocusScope` delle scorciatoie (`forward-focus`).
- Una funzione `focus-shortcuts()` restituisce la tastiera quando si chiude un overlay o una modale: risultato, Liste, Preferenze, Informazioni, menu, cambio di scheda. La chiamano anche il tocco sulla scena e la conferma dei campi a riga singola (titolo, testo di una voce, nuova lista).
- Ctrl/Cmd+Invio estrae anche da un campo di testo. Si intercetta prima del campo con `capture-key-pressed`, ma non mentre è aperto un overlay.
- Dopo aver aggiunto voci, la tastiera resta nel campo di aggiunta, per scriverne diverse di fila **(scelta mia; il proprietario può preferire che torni alle scorciatoie)**.
- Invio su un campo vuoto restituisce la tastiera alle scorciatoie. Su un campo vuoto, Ctrl/Cmd+Z annulla la lista e Ctrl+Y o Ctrl+Maiusc+Z ripetono.

### Incolla multi-riga

- Il campo di aggiunta diventa un `TextEdit` delle std-widgets, alto 44 px. Cresce fino a 5 righe, poi scorre **(scelta mia: più alto dei 32 px del `LineEdit`, uguale su ogni OS)**.
- Invio senza Maiusc aggiunge, Maiusc+Invio va a capo. Le righe incollate si aggiungono all'Invio, non mentre si incolla.
- La divisione in righe resta quella di `sorte-core` (`\n`, `\r\n`, `\r`; le righe vuote si scartano).

### Suono di partenza, stop manuale, HUD

- Lo 0 della rotazione cade un "anticipo audio" dopo la pressione del tasto. Fino ad allora la scena mostra lo stato di riposo, e audio e orologio dei fotogrammi condividono lo stesso istante.
- L'anticipo vale `max(2·periodo del callback + latenza + ritardo UI, 60 ms)`. Il ritardo della UI è stimato in 2 periodi del monitor.
- Il lancio con il mouse non ha anticipo: la ruota si muove già sotto la mano **(scelta mia)**.
- L'anticipo non ha un tetto, e F12 lo mostra perché il proprietario possa giudicarlo al cancello manuale **(scelta mia)**.
- Senza dispositivo audio resta il minimo di 60 ms, così il comportamento è identico con e senza suono.
- Lo stop manuale passa al ripiano un "anticipo" dopo la pressione, senza far ripartire l'orologio. Una coreografia di giunzione (`StopSplice`, in `sorte-app`, quindi senza cambiare il contratto) disegna la corsa prima del cambio e il ripiano dopo. Anche gli eventi seguono la giunzione: quelli della corsa fino al cambio, poi quelli del ripiano spostati. Il cricchetto si spegne in dissolvenza al cambio.
- Il seqlock di `AudioAnchor` riceve le barriere di memoria (Release in scrittura, Acquire in lettura) e un test di stress che non vede mai istantanee miste.

### Avvio robusto, avvisi, errori di salvataggio

- Un `settings.json` o `data-dir.json` danneggiato viene rinominato in `<nome>.corrupt-AAAAMMGGTHHMMSSZ` accanto all'originale, e l'app parte con i valori predefiniti.
- Un `settings.json` illeggibile, o danneggiato ma non rinominabile, non si sovrascrive mai in quella sessione.
- Le liste danneggiate si mettono da parte allo stesso modo. Quelle scritte da un Sorte più recente (schema > 1) e quelle illeggibili restano dove sono.
- Un puntatore `data-dir.json` a una cartella mancante mantiene il comportamento di oggi. Lo si decide nel sotto-progetto 8. Se però la creazione di quella cartella personalizzata fallisce all'avvio, Sorte apre la cartella predefinita per la sessione con un avviso e lascia intatto il puntatore *(scelta mia; per ripristinare il blocco all'avvio basta tornare ad aprire i percorsi risolti con `Store::open` in `run()`)*. Lo si rivede nel sotto-progetto 8.
- Gli avvisi sono una pila di banner chiudibili in alto a destra sulla scena, raggiungibili con Tab, uno per argomento. Rust passa solo dati: tipo di avviso, conteggio, percorso, titolo e motivo (permesso negato, sola lettura, disco pieno, mancante, danneggiato, altro). Slint li formula con `@tr`, plurali compresi.
- Il salvataggio automatico riferisce i fallimenti alla UI con un canale e un risveglio dell'event loop (`upgrade_in_event_loop`). Conserva l'ultima versione non salvata e riprova ogni 5 s (10 × il ritardo di 500 ms). Lo dice una volta per fallimento e una volta al recupero, e al recupero l'avviso sparisce.
- Uscire mentre i salvataggi falliscono resta come oggi: un ultimo tentativo e un messaggio su stderr. Una conferma all'uscita arriverà in un sotto-progetto successivo.
- Se una lista non si apre a metà sessione, compare un avviso. Se è danneggiata o mancante, esce dall'elenco.

### Elenco delle liste, fsync, limite di annullamento

- I riepiloghi delle liste si leggono una volta all'avvio e poi si aggiornano in memoria quando si crea, duplica, elimina, apre o modifica una lista. L'ordine è dal più recente, a parità per id.
- `write_atomic` sincronizza anche la cartella dopo la rinomina (su Unix; su Windows no). Ignora gli errori `Unsupported` e `InvalidInput` dei filesystem che non lo permettono. Gli errori sul file temporaneo nominano il file di destinazione.
- La cronologia di annullamento tiene gli ultimi 100 passi e scarta i più vecchi, circa 20 MB al massimo con 1.000 voci.

### Modelli della UI, cursori, banner del picker

- Le righe delle voci portano il proprio `EntryId`, e i callback delle righe passano l'id invece della posizione. Un id che non esiste più (un callback arrivato dopo un annullamento) non fa nulla.
- I modelli Slint si aggiornano sul posto: si cambiano solo le righe cambiate, si inseriscono le nuove e si tolgono le sparite. Così scorrimento, focus e le future selezioni e filtri sopravvivono.
- I cursori mostrano l'anteprima mentre si trascinano e registrano una sola modifica al rilascio. I cursori delle Preferenze, che sono impostazioni dell'app, non entrano in annulla/ripeti e salvano una volta al rilascio.
- Il banner "servono almeno 2 voci" diventa generico. Legge l'intervallo di voci del picker attivo e l'errore di `prepare`, e lo formula Slint.

I dettagli (callback, API del controller, test) sono nel piano.

### Tema e lingua "Sistema", testi in `@tr`

- **Tema.** Il tema "Sistema" lo legge Slint, che segue già il sistema operativo:
  - su Windows e macOS con l'evento di tema di winit;
  - su Linux con il portale XDG.

  I `Tokens` derivano chiaro e scuro da `Palette`. Rust rispecchia solo il colore della scena, che riceve da un callback di cambio.

  Scartati:
  - l'evento di winit in Rust, che su Linux/X11 non arriva;
  - il crate `dark-light`, che con D-Bus duplicherebbe il portale di Slint.

  Limite accettato: dopo Chiaro o Scuro e ritorno a Sistema nella stessa sessione, il logo "Made with Slint" nelle Informazioni resta nella variante chiara fino al riavvio.
- **Lingua.** La lingua "Sistema" si legge all'avvio dalla lista di lingue preferite del sistema operativo (`sys-locale`) e vince la prima supportata: `it`, `it-IT` e `it_CH.UTF-8` danno italiano. `C` e `POSIX` contano come inglese, come in gettext.
- **Testi da Rust a Slint.** Escono da Rust e passano a Slint con `@tr`:
  - il riepilogo delle voci: "Voci attive: {0} su {1}";
  - il conteggio delle estrazioni, al plurale;
  - le azioni della cronologia;
  - l'intervallo di voci del picker;
  - gli avvisi.

  La cronologia mostra l'ora locale (`AAAA-MM-GG HH:MM`) invece di UTC. L'aiuto da riga di comando è in inglese come gli altri messaggi della CLI.
- **Contenuto predefinito delle liste (scelta mia).** La lista iniziale ("Pranzo" o "Lunch"), la nuova lista ("Nuova lista", "Opzione N") e il suffisso di copia ("(copia)" o "(copy)") seguono la lingua dell'interfaccia, attraverso `@tr`. Una volta salvati sono dati dell'utente e non si traducono più. Per tornare indietro basta togliere il compito corrispondente: le stringhe restano italiane.
- **Test del catalogo.** Un test estrae ogni `@tr` dai file `.slint`, con argomenti, contesti e plurali, e fallisce in tre casi:
  - se il `.po` italiano non ha una traduzione completa;
  - se una traduzione perde un segnaposto;
  - se il catalogo tiene una stringa che l'interfaccia non usa più.

### Contrasto delle etichette

- L'inchiostro delle etichette è nero puro o bianco puro, quello con il contrasto WCAG maggiore. Su ogni colore opaco il caso peggiore è √21 ≈ 4,58:1. Cambiano cobalto e magenta, che passano al testo nero; la tavolozza resta com'è.
- Un colore di voce semitrasparente si disegna opaco, composto sul bianco, e l'inchiostro si sceglie su quel risultato. Lo stesso spicchio appare così su ogni sfondo e con entrambi i renderer **(scelta mia)**. Quando arriverà l'input `Theme` del sotto-progetto 7 si potrà comporre sul colore della pagina.

## Cosa resta al costruttore

Il piano fissa file, firme, nomi e test. Il costruttore sceglie:

- la forma interna delle funzioni;
- i messaggi di errore dei test;
- l'ordine dei campi nelle struct;
- la disposizione esatta dei banner, dentro i token esistenti.

Quando il codice contraddice il piano, il piano va corretto e il dubbio annotato nel resoconto del compito.

## Verifica

- **Automatica.** fmt, clippy con `-D warnings`, `cargo test --workspace` e `cargo deny check`, tutti verdi. I test nuovi coprono:
  - focus e tastiera, con il banco di prova Slint senza finestra;
  - incolla;
  - anticipo e giunzione dello stop;
  - seqlock;
  - recupero all'avvio, avvisi e riprova dei salvataggi;
  - riepiloghi;
  - limite di annullamento;
  - righe per id e aggiornamento sul posto;
  - cursori;
  - tema e lingua;
  - catalogo;
  - contrasto.
- **Manuale, per il proprietario.** La lista completa è alla fine del piano:
  - tema e lingua su ogni OS;
  - suono di partenza e stop sul dispositivo vero;
  - aspetto del campo di aggiunta e dei banner nei due temi;
  - etichette nere su cobalto e magenta.

## Documenti da aggiornare con il lavoro

- **`docs/design.md`**:
  - dove va la tastiera dopo l'aggiunta;
  - l'anticipo audio e la giunzione dello stop;
  - i colori semitrasparenti;
  - gli avvisi;
  - la regola del contenuto predefinito;
  - inoltre le versioni ferme a Slint 1.18 e Vello 0.11.
- **`CLAUDE.md` e `docs/api-notes.md`**:
  - `i-slint-backend-testing` bloccato insieme a Slint;
  - cosa abbiamo verificato del focus e di `Palette` in Slint 1.19.1.
