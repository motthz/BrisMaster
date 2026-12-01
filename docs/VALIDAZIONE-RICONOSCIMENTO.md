# Validazione appaiata del riconoscimento

Il confronto usa la più recente release stabile nella storia della candidata.
Entrambi i binari usano lo stesso banco di prova e partono con memoria delle
carte isolata. La verità delle partite arriva soltanto ai controlli del banco.
I log registrano i due commit e restano disponibili come artefatto della CI.

| Banco | Casi | Controlli |
|---|---:|---|
| Aspetto del tavolo | 24 | Esito, interventi, letture, ruoli, prese, punti e ritardi |
| Sessioni sintetiche da immagini | 33 | Ogni prima apparizione, 40 giocate, 20 checkpoint, punti e disponibilità del consiglio |
| Tavoli di riserva | 4 | Partita completa con registro esatto e interventi |

Le sessioni includono le prove della 0.6.24 e della 0.6.25, tre distribuzioni
nuove e quattro coppie di scenario e seme riservate. Le nuove distribuzioni
combinano perdita di cattura, movimento e carte piccole. Una presa recuperata
più avanti non compensa una nuova giocata errata o mancante. Il controllo
rifiuta anche un consiglio diventato errato o indisponibile a un turno già
utilizzabile.

## Riproduzione

Preparare due checkout con cartelle di compilazione indipendenti. Copiare
solo `crates/app/src/assistant/session_replay.rs` dalla candidata al riferimento
per adottare la stessa strumentazione di test. Compilare in entrambi i checkout
con `cargo test --release -p brismaster --no-run` e usare i due eseguibili
riportati da Cargo.

```bash
python scripts/audit-brisco/run_recognition_matrix.py "$BIN_BASE" risultati/base
python scripts/audit-brisco/run_recognition_matrix.py "$BIN_CANDIDATA" risultati/candidata
python scripts/audit-brisco/check_recognition_matrix.py risultati/base risultati/candidata
```

Per una singola divergenza, impostare `BRIS_WINDOW_TRACE=1` e
`BRIS_ADVICE_TRACE=1` e lanciare direttamente il binario dei test.
`BRIS_WINDOW_SEED` e `BRIS_STRESS_WINDOW` selezionano una distribuzione e
uno scenario in `window_changes_during_whole_games`. Il tracciato mostra
mano e tavolo attesi, identità lette con margine e ultimi eventi registrati.
Per il banco aspetto, `BRIS_STRESS_LOG=1` e `TUTTI_RITARDI=1` mostrano
l'evoluzione dei fotogrammi e del registro.

## Partita annotata e desktop Windows

Per un replay da acquisizione reale usare `replay_briscola_annotata` con
`BRIS_REPLAY_SESSIONE` impostato al percorso del manifest. Verificare che
l'annotazione contenga le 40 giocate e i 20 checkpoint. I checkpoint in
formato 1 permettono di controllare l'esattezza di mano, briscola, tavolo
e carte uscite. I replay sintetici controllano anche punti e tallone
durante la partita.

Su Windows interattivo eseguire il test della cattura usata dall'app.

```powershell
cargo test --release -p brismaster native_window_move_resize_minimize_restore -- --ignored --nocapture
```

Riportare separatamente il risultato del desktop interattivo, delle
sessioni annotate e dei banchi sintetici. Per i tempi di lettura usare
`BRIS_PROFILO_CARTE=1` sullo stesso hardware e corpus con esecuzioni
alternate, separando rilevamento e classificazione. Conservare mediana
e 95° percentile con il numero di campioni.
