# BrisMaster 0.7.0.1

## Carte piccole e riquadri del sito

- Sui siti con carte piccole, un riquadro bianco della misura di una carta con un numero grande (un punteggio, un contatore) messo sotto le carte giocate non viene più preso per la mia giocata. Prima la mia carta veniva letta sempre come la stessa carta sbagliata, con sicurezza.
- Quando sul tavolo ci sono tre o più sagome in piedi, la mia carta è la più bassa fra quelle riconosciute bene; se nessuna lo è, resta la regola di prima.

## Risultati di verifica

- Nuovo caso di prova (carte da 110 px con le scritte del sito, due mazzi, quattro tavolate): la mia giocata letta giusta in 8 casi su 8, prima 0 su 8 (4 letture sicure sbagliate e 4 incerte).
- Nuovo banco su compressione JPEG (qualità 85, 60, 35, 15) e zoom del browser (80%, 90%, 110%, 125%, 150%): 1728 letture, tutte giuste e sicure; prima 28 letture sicure sbagliate e 28 incerte, tutte su questo riquadro.
- Confronto appaiato con la 0.7.0 (61 casi: aspetto del tavolo, sessioni sintetiche, tavoli di riserva): nessuna regressione.

## Installazione

Scarica **BrisMaster-Setup.exe** da **Assets** per installare o aggiornare l’app in Windows. **BrisMaster.exe** è la versione portatile.
