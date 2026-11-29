# Massima 2.0, fase 4: 300 idee nuove

Fase 4 del piano di Massima 2.0: 300 idee **nuove** (B1-100 bot, S1-100 strategie, M1-100
idee) da passare poi all'imbuto della fase 5 (1.000, 10.000, 100.000 partite contro Massima e
contro il bot umano, punteggio −1/0/+1 per validatore rispetto ai range della fase 1, fuori chi
fa ≤ 0). Regole decise da Motthz: solo idee nuove, al massimo 2 s per mossa.

**Escluse perché già provate** (71 idee della 0.6.0, `bench/0.6.0/`, e curve della fase 2):
iterazioni, mani dedotte, esplorazione UCB, minimo delle mani, temperatura della deduzione e suo
programma inizio/fine, peso dei punti (pts), mosse casuali nelle simulazioni, riuso dei mondi,
velo e ombra, alberi multipli mediati, finale esatto 0/pre-finale (prefin, mondi), rsolve,
manopole della politica delle simulazioni (tb, tm, lb, os), rete di valore e rete onesta,
guida con la rete di politica e con la rete distillata da Massima, reti più grandi per la
deduzione, deduzione esatta, rete auto-allenata (sola, in ricerca, nelle simulazioni, come
spareggio), più tempo sulle aperture/risposte/pre-finale/prima mossa, dubbio, avanti/sotto,
scelta per media, varia, modelli umani a manopole nell'albero o nelle simulazioni, adatta e
fiducia, sfrutta con lo stile noto.

Ogni idea ha un **meccanismo**, che dice come si gioca nel simulatore:

- **K**: combinazione di manopole già esistenti (nessun codice nuovo).
- **U**: usa il bot umano della fase 3 (`umano-vero`), che prima non esisteva.
- **R**: regola di gioco usata come spareggio sulla radice di Massima: fra le carte con visite
  entro il 3% della migliore si gioca quella che rispetta la regola (`regola:NOME`).
- **A**: algoritmo o modifica nuova della ricerca.

Base di ogni idea, salvo dove detto: Massima, cioè `infer:20000:1:1000:0.25`.

## B1-100: bot

| Id | Idea | Mecc. |
|---|---|---|
| B1 | Massima a 160.000 iterazioni con 3.000 mani dedotte (i due punti migliori della fase 2 insieme, mai provati insieme) | K |
| B2 | 320.000 iterazioni con 3.000 mani (1,8 s a mossa) | K |
| B3 | 160.000 iterazioni con 2.000 mani | K |
| B4 | 80.000 iterazioni con 3.000 mani | K |
| B5 | 160.000 iterazioni con 5.000 mani | K |
| B6 | 240.000 iterazioni con 3.000 mani | K |
| B7 | Deduzione con il bot umano al posto della rete di politica (pesa le mani con la probabilità che una persona avrebbe giocato così) | U |
| B8 | B7 con temperatura 0,5 sul bot umano | U |
| B9 | B7 con temperatura 2 | U |
| B10 | Deduzione con la media delle due politiche: rete 50%, bot umano 50% | U |
| B11 | Media rete 75%, bot umano 25% | U |
| B12 | Media rete 25%, bot umano 75% | U |
| B13 | Riconoscimento dell'avversario in partita: probabilità bayesiana "persona" (bot umano) contro "motore" (rete), e deduzione con la miscela aggiornata a ogni carta | U |
| B14 | B13 con probabilità iniziale "persona" 0,8 | U |
| B15 | B13 con probabilità iniziale "persona" 0,2 | U |
| B16 | Bot umano come avversario nell'albero, peso 0,2 | U |
| B17 | Bot umano nell'albero, peso 0,5 | U |
| B18 | Bot umano nell'albero, peso 1 (risposta migliore contro una persona) | U |
| B19 | Bot umano nelle simulazioni, peso 0,3 | U |
| B20 | Bot umano nelle simulazioni, peso 1 | U |
| B21 | Bot umano nell'albero solo quando il riconoscimento (B13) dice "persona" oltre 0,7 | U |
| B22 | B7 + B16: deduzione e avversario umani insieme | U |
| B23 | B13 + B21: riconosce l'avversario e lo usa sia per dedurre sia nell'albero | U |
| B24 | Sequential halving alla radice al posto dell'UCB (budget a metà per volta alle carte migliori) | A |
| B25 | Gumbel alla radice: rumore di Gumbel sulle valutazioni e sequential halving | A |
| B26 | UCB1-Tuned (varianza delle ricompense) in tutto l'albero | A |
| B27 | UCB-V con costante 1 | A |
| B28 | Thompson sampling (Beta) ai nodi dell'avversario | A |
| B29 | Thompson sampling in tutto l'albero | A |
| B30 | EXP3 ai nodi dell'avversario (l'avversario non sa le mie carte: scelta mista) | A |
| B31 | Regret matching ai nodi dell'avversario (smooth UCT) | A |
| B32 | Smooth UCT con miscela 0,1 verso la strategia media | A |
| B33 | MCTS-Solver: i rami a mazzo vuoto già risolti esatti non si riesplorano | A |
| B34 | RAVE (AMAF per carta) con peso che svanisce a 300 visite | A |
| B35 | RAVE che svanisce a 1.000 visite | A |
| B36 | Ricompensa a scalini: 1 vittoria, 0,5 pari, 0 sconfitta, più un bonus solo se si vince largo (≥ 80 punti) | A |
| B37 | Ricompensa "punti di distanza da 60" saturata a ±20 | A |
| B38 | Massimo invece della media nei nodi miei vicini alla foglia (backup misto media/massimo 0,2) | A |
| B39 | Backup misto media/massimo 0,5 | A |
| B40 | Virtual loss con 4 thread nello stesso albero (4 volte le iterazioni nello stesso tempo, sul PC) | A |
| B41 | Radici parallele su 4 thread sommando le visite, ogni albero a 20.000 iterazioni | A |
| B42 | Radici parallele su 4 thread a 40.000 iterazioni ciascuna | A |
| B43 | Ricerca a profondità due con risolutore esatto da mazzo ≤ 4 pesato dalla deduzione (expectimax sulle mani dedotte) | A |
| B44 | Alpha-mu (Cazenave) con M = 1 da mazzo ≤ 4 | A |
| B45 | Alpha-mu con M = 2 da mazzo ≤ 4 | A |
| B46 | Alpha-mu con M = 3 da mazzo ≤ 2 | A |
| B47 | CFR sul finale a informazione imperfetta da mazzo ≤ 2 (pochi mondi, risolto davvero) | A |
| B48 | CFR sul finale da mazzo ≤ 4 | A |
| B49 | CFR+ sul finale da mazzo ≤ 4 | A |
| B50 | CFR sul finale da mazzo ≤ 4 con le mani pesate dalla deduzione | A |
| B51 | CFR sul finale da mazzo ≤ 6 con campionamento dei mondi (Monte Carlo CFR) | A |
| B52 | CFR sul finale con strategia giocata = la carta più probabile invece che estratta | A |
| B53 | Albero con nodi di pescata espliciti (la carta pescata è un evento, non fissata dal mondo) | A |
| B54 | Determinizzazione "da avversario": nei mondi l'avversario immagina la mia mano dalla sua deduzione con la rete | A |
| B55 | Livello 1: l'avversario nell'albero è Massima a 500 iterazioni | A |
| B56 | Livello 1 con Massima a 2.000 iterazioni nelle simulazioni dei primi 2 livelli | A |
| B57 | Ricerca a due fasi: 30% delle iterazioni con tutte le carte, poi il resto solo sulle due migliori | A |
| B58 | Due fasi con le tre migliori | A |
| B59 | Simulazioni con il bot umano per entrambi i giocatori (simulazioni "umane") | U |
| B60 | Simulazioni miste: 50% politica attuale, 50% bot umano per entrambi | U |
| B61 | Simulazioni con il bot umano solo per l'avversario e la politica attuale per me | U |
| B62 | Simulazioni a carte coperte: ognuno gioca vedendo solo la propria mano (politica onesta nelle simulazioni) | A |
| B63 | Simulazioni a carte coperte solo per l'avversario | A |
| B64 | Simulazioni troncate a 6 carte giocate e poi risolutore esatto se il mazzo è ≤ 6 | A |
| B65 | Valutazione della foglia: media di 2 simulazioni dallo stesso nodo | A |
| B66 | Valutazione della foglia: media di 4 simulazioni | A |
| B67 | Mondi stratificati per numero di briscole dell'avversario (proporzioni della deduzione rispettate) | A |
| B68 | Mondi stratificati per carichi (assi e tre) dell'avversario | A |
| B69 | Mondi a bassa discrepanza (ogni mano dedotta usata in giro, senza estrazioni ripetute) | A |
| B70 | Mondi pesati invece che ricampionati: ogni iterazione usa una mano con il suo peso nella ricompensa | A |
| B71 | Deduzione a due livelli: si pesano anche le carte che l'avversario pensa che io abbia | A |
| B72 | Deduzione che usa anche le prese lasciate andare (carichi non presi = nessuna carta che prende) con regola esplicita | A |
| B73 | Deduzione che ricorda le pescate: la briscola scoperta presa dall'avversario resta certa fino a quando la gioca (verifica e correzione) | A |
| B74 | Ensemble di due motori: Massima e B7, gioca la carta con la somma delle visite | U |
| B75 | Ensemble Massima + B18 (normale + contro persone) | U |
| B76 | Ensemble Massima + B24 | A |
| B77 | Voto a maggioranza di 3 ricerche indipendenti da 20.000 iterazioni (tre semi) | A |
| B78 | Voto di 5 ricerche da 20.000 | A |
| B79 | Massima con mazzo ≤ 2 che usa CFR (B47) e altrove 160.000 iterazioni (B1) | A |
| B80 | B1 + B7 | U |
| B81 | B1 + B13 | U |
| B82 | B1 + B24 | A |
| B83 | B1 + B33 | A |
| B84 | B1 + B48 | A |
| B85 | B2 + B7 | U |
| B86 | B2 + B33 | A |
| B87 | Massima con le iterazioni distribuite per difficoltà: stop anticipato quando la migliore ha il 70% delle visite, iterazioni risparmiate alla mossa dopo | A |
| B88 | Stop anticipato al 60% | A |
| B89 | Stop anticipato con banca: le iterazioni risparmiate vanno alle mosse in dubbio | A |
| B90 | Tempo fisso di 1 s per mossa invece delle iterazioni (più iterazioni dove la ricerca è veloce, a fine mazzo) | A |
| B91 | Tempo fisso di 1,8 s | A |
| B92 | Iterazioni proporzionali alle carte giocabili sconosciute (più mondi possibili, più iterazioni), a parità di totale | A |
| B93 | Albero condiviso per tutta la presa: la risposta riusa l'albero cercato in apertura | A |
| B94 | Albero condiviso con la presa dell'avversario: dopo la sua carta si riparte dal ramo già esplorato | A |
| B95 | Ricerca speculativa: durante la mossa dell'avversario si cerca già la risposta a ogni sua carta (poi si usa quella giusta) | A |
| B96 | B95 con il tempo dell'avversario uguale al proprio | A |
| B97 | Politica distillata dal bot B1 (rete che imita B1) usata come guida dell'albero a 20.000 iterazioni | A |
| B98 | Rete di valore allenata sulle partite di B1 contro sé stesso, nelle foglie col mazzo lungo (peso 0,25) | A |
| B99 | Risolutore esatto a mazzo vuoto con tutti i finali memorizzati (tabella, stesso risultato, più tempo alle altre mosse) | A |
| B100 | Il migliore fra B1-B99 con i suoi due compagni migliori (combinazione finale, scelta in fase 5) | K |

## S1-100: strategie di gioco (spareggio sulla radice)

Ogni regola decide solo fra carte che Massima giudica quasi uguali (visite entro il 3% della
migliore). "Liscio" = carta senza punti non di briscola; "carico" = asso o tre non di briscola.

| Id | Regola | Mecc. |
|---|---|---|
| S1 | Apri con il liscio più basso | R |
| S2 | Non aprire con una briscola finché nel mazzo restano almeno 10 carte | R |
| S3 | Non aprire mai con un carico finché c'è il mazzo | R |
| S4 | Apri con una figura (fante, cavallo, re) piuttosto che con un liscio | R |
| S5 | Apri con il liscio del seme di cui sono già usciti asso e tre | R |
| S6 | Apri con il seme di cui ho più carte | R |
| S7 | Apri con il seme di cui ho meno carte | R |
| S8 | Apri con il seme con più carte ancora sconosciute | R |
| S9 | Apri con il seme con meno carte ancora sconosciute | R |
| S10 | Apri con una briscola bassa quando sono avanti di almeno 20 punti | R |
| S11 | Apri con un carico quando tutte le briscole sono uscite o sono mie | R |
| S12 | A mazzo vuoto apri con la carta che l'avversario non può prendere, se c'è | R |
| S13 | A mazzo vuoto apri con la briscola più alta se ne ho due o più | R |
| S14 | Apri con il re piuttosto che con il cavallo o il fante | R |
| S15 | Apri con il fante piuttosto che con il re | R |
| S16 | Con 2 carte nel mazzo (penultima presa) apri per perdere se la briscola scoperta vale almeno 4 punti | R |
| S17 | Con 2 carte nel mazzo apri per prendere se la briscola scoperta è un liscio | R |
| S18 | Apri con la carta che non lascia all'avversario una presa di punti | R |
| S19 | Non aprire con il 7 di briscola nella prima metà del mazzo | R |
| S20 | Apri con il 2 di briscola quando ne ho altre | R |
| S21 | Rispondi prendendo con il seme invece che con la briscola, quando si può | R |
| S22 | Rispondi prendendo con la carta più povera che prende | R |
| S23 | Non tagliare un liscio con la briscola finché nel mazzo restano almeno 10 carte | R |
| S24 | Taglia un liscio con la briscola più bassa quando il mazzo ha al più 6 carte | R |
| S25 | Prendi sempre un carico, con la carta più povera che lo prende | R |
| S26 | Su un liscio che non prendo, rispondi con il mio liscio più basso | R |
| S27 | Non regalare mai punti sulla presa avversaria: se non prendo, carta senza punti | R |
| S28 | Su una figura avversaria prendi con l'asso o il tre dello stesso seme | R |
| S29 | Su una figura avversaria lascia passare se dovrei usare una briscola | R |
| S30 | Prendi le prese con almeno 10 punti sul tavolo | R |
| S31 | Lascia passare le prese con 0 punti sul tavolo | R |
| S32 | Tieni l'asso di briscola fino a quando nel mazzo restano al più 4 carte | R |
| S33 | Tieni il tre di briscola fino a quando nel mazzo restano al più 4 carte | R |
| S34 | Tieni almeno una briscola fino alla fine del mazzo | R |
| S35 | Usa per prima la briscola più bassa per tagliare | R |
| S36 | Con 2 carte nel mazzo rispondi per perdere se la briscola scoperta vale almeno 4 punti | R |
| S37 | Con 2 carte nel mazzo rispondi per prendere se la briscola scoperta è un liscio | R |
| S38 | Prendi se i punti sul tavolo mi portano a 61 | R |
| S39 | Se l'avversario è ad almeno 50 punti, non lasciargli prese con punti | R |
| S40 | Se sono ad almeno 50 punti, prendi le prese con almeno 4 punti | R |
| S41 | Su un carico avversario prendi con la briscola più bassa | R |
| S42 | Su un carico avversario prendi con il seme se posso (asso sul tre) | R |
| S43 | Su una briscola avversaria non rispondere con una briscola alta | R |
| S44 | Su una briscola bassa avversaria prendi con l'asso o il tre di briscola se mazzo ≤ 4 | R |
| S45 | Rispondi con un carico solo se prende | R |
| S46 | Rispondi con il re o il cavallo invece del liscio se l'avversario non può più prendere quel seme | R |
| S47 | Rispondi conservando la coppia asso-tre dello stesso seme | R |
| S48 | Rispondi conservando l'ultima briscola | R |
| S49 | Rispondi conservando l'ultimo liscio (carta da buttare dopo) | R |
| S50 | Rispondi senza svuotarti di un seme (tieni la varietà) | R |
| S51 | Rispondi svuotandoti di un seme corto (per tagliare dopo) | R |
| S52 | Se sono avanti, preferisci la carta che minimizza i punti dell'avversario in questa presa | R |
| S53 | Se sono indietro, preferisci la carta che massimizza i miei punti in questa presa | R |
| S54 | Se sono indietro di almeno 20 punti, apri con un carico | R |
| S55 | Se sono avanti di almeno 20 punti, non giocare carichi | R |
| S56 | Nelle prime 4 prese non usare briscole | R |
| S57 | Nelle prime 4 prese prendi solo prese con carichi | R |
| S58 | Nelle ultime 3 prese (mazzo vuoto) gioca la briscola più alta per prima | R |
| S59 | Nelle ultime 3 prese gioca il carico per ultimo | R |
| S60 | Nelle ultime 3 prese apri con la carta più bassa del seme più lungo dell'avversario (noto) | R |
| S61 | Preferisci la carta già "morta" (tutte le carte che la battono sono uscite) per prendere | R |
| S62 | Preferisci aprire con una carta morta | R |
| S63 | Non aprire con un carico se l'avversario ha ancora l'asso o il tre dello stesso seme (sconosciuti) | R |
| S64 | Apri con il carico del seme in cui l'avversario è probabilmente vuoto (dedotto) | R |
| S65 | Apri con il seme in cui l'avversario ha già risposto lisciando | R |
| S66 | Apri con il seme che l'avversario ha appena aperto | R |
| S67 | Non aprire con il seme che l'avversario ha appena aperto | R |
| S68 | Rispondi con una carta dello stesso seme anche se non prende (non obbligatorio, ma conserva le briscole) | R |
| S69 | Pesca: se la briscola scoperta è l'asso o il tre, cerca di perdere la penultima presa anche con 4 carte nel mazzo | R |
| S70 | Se la briscola scoperta è mia (pescata), giocala per ultima fra le briscole | R |
| S71 | Se la briscola scoperta è alta, gioca il 2 di briscola prima delle altre briscole | R |
| S72 | Preferisci prendere con la carta che lascia in mano più punti | R |
| S73 | Preferisci prendere con la carta che lascia in mano più briscole | R |
| S74 | Preferisci non prendere quando prendendo apro io la presa dopo con una mano debole (nessun liscio) | R |
| S75 | Preferisci prendere quando la mia mano ha lisci per aprire | R |
| S76 | Preferisci il liscio di un seme di cui l'avversario ha ancora carichi (lo costringe a scegliere) | R |
| S77 | Quando l'avversario ha 0 briscole possibili (dedotto o tutte note), apri con i carichi | R |
| S78 | Quando l'avversario ha tutte le briscole alte possibili, apri con i lisci | R |
| S79 | Contro la carta più alta di un seme, rispondi con il liscio dello stesso seme | R |
| S80 | Prendi con la briscola un re o un cavallo solo se mazzo ≤ 10 | R |
| S81 | Prendi un fante solo con il seme | R |
| S82 | Quando i punti sul tavolo più quelli in mano bastano per 61, gioca i carichi subito | R |
| S83 | Quando l'avversario può arrivare a 61 con questa presa, prendi a ogni costo | R |
| S84 | Con mazzo ≤ 6 conta le briscole uscite: se ne restano al più 2 sconosciute, apri con i carichi | R |
| S85 | Con mazzo ≤ 6, se ho più briscole sconosciute dell'avversario (dedotto), apri con briscola | R |
| S86 | Gioca la carta con il minor valore "di perdita": punti + 10 se briscola | R |
| S87 | Gioca la carta con il maggior valore di forza fra le quasi uguali | R |
| S88 | Gioca la carta con il minor valore di forza fra le quasi uguali | R |
| S89 | Fra le quasi uguali, la carta preferita dal bot umano (gioca "come una persona" nei pareggi) | U |
| S90 | Fra le quasi uguali, la carta meno preferita dal bot umano (gioca "dove la persona non si aspetta") | U |
| S91 | Fra le quasi uguali, la carta preferita dalla rete di politica | R |
| S92 | Fra le quasi uguali, la carta con più punti attesi | R |
| S93 | Fra le quasi uguali, la carta con più vittorie attese ignorando i punti | R |
| S94 | Fra le quasi uguali, la carta con meno varianza dei risultati | A |
| S95 | Fra le quasi uguali, la carta con più varianza (se sono indietro) | A |
| S96 | Fra le quasi uguali, la carta che svela meno (quella che la rete dell'avversario si aspetta di più) | R |
| S97 | Fra le quasi uguali, la carta che svela di più al contrario (sorpresa) | R |
| S98 | Spareggio S89 solo contro avversari riconosciuti come persone (B13) | U |
| S99 | Margine dello spareggio 1% con la migliore regola fra S1-S98 | R |
| S100 | Margine dello spareggio 6% con la migliore regola fra S1-S98 | R |

## M1-100: idee su credenze, obiettivo, tempo e sicurezza

| Id | Idea | Mecc. |
|---|---|---|
| M1 | Deduzione che ignora le prime 2 carte dell'avversario (all'inizio gioca a caso più spesso) | A |
| M2 | Deduzione che pesa di più le risposte che le aperture | A |
| M3 | Deduzione che pesa di più le aperture che le risposte | A |
| M4 | Deduzione con la politica a temperatura diversa per aperture (0,7) e risposte (1,3) | A |
| M5 | Deduzione che dimentica: le carte giocate 10 prese fa contano metà | A |
| M6 | Deduzione con le mani campionate senza sostituzione (1.000 mani tutte diverse) | A |
| M7 | Deduzione con le mani campionate tra le compatibili per enumerazione completa quando sono ≤ 5.000 | A |
| M8 | Deduzione con enumerazione completa quando sono ≤ 20.000 | A |
| M9 | Deduzione ricalcolata solo dopo le carte avversarie (riuso fra le mie mosse) e mani in più nello stesso tempo | A |
| M10 | Deduzione che aggiunge l'informazione delle pescate: la carta pescata dall'avversario non è mai la briscola scoperta salvo l'ultima | A |
| M11 | Mondi: 10% di mani uniformi mescolate alle dedotte (protezione dagli errori della deduzione) | A |
| M12 | Mondi: 25% di mani uniformi | A |
| M13 | Mondi: le mani con peso sotto 0,1% eliminate prima di campionare | A |
| M14 | Mondi: le mani con peso sopra 20% limitate al 20% | A |
| M15 | Mondi: radice quadrata dei pesi (deduzione più prudente) | A |
| M16 | Mondi: pesi al quadrato (deduzione più decisa) | A |
| M17 | Mondi rinnovati ogni 1.000 iterazioni dalla deduzione aggiornata con le statistiche dell'albero | A |
| M18 | Ricompensa con i punti contati solo a mazzo vuoto | A |
| M19 | Ricompensa con i punti contati solo quando la partita è in bilico (55-65) | A |
| M20 | Ricompensa che vale 1 per 61 punti e cresce di poco fino a 120 (curva logistica) | A |
| M21 | Obiettivo "non perdere": pari conta 0,7 | A |
| M22 | Obiettivo pari = 0,3 | A |
| M23 | Obiettivo per la serie: in vantaggio gioca per il sicuro (varianza bassa), in svantaggio per la varianza | A |
| M24 | Iterazioni raddoppiate quando la mossa vale molti punti (carichi sul tavolo o in mano) | A |
| M25 | Iterazioni dimezzate quando ho solo lisci dello stesso valore (mosse quasi uguali) | A |
| M26 | Iterazioni dimezzate quando la stessa carta vince tutte le prime 5.000 iterazioni | A |
| M27 | Iterazioni raddoppiate a mazzo 4-10 (prima del finale esatto), dimezzate a inizio partita | A |
| M28 | Iterazioni raddoppiate nelle prime 2 prese | A |
| M29 | Mosse equivalenti unite: due lisci dello stesso seme e senza punti cercati come una sola carta | A |
| M30 | Mosse equivalenti unite anche fra semi diversi se nessuna carta di quei semi è ancora in gioco | A |
| M31 | Simmetria dei semi: gli alberi dei semi non di briscola indistinguibili condividono le statistiche | A |
| M32 | Cache delle posizioni a mazzo vuoto risolte, condivisa fra le mosse della partita | A |
| M33 | Cache delle simulazioni ripetute (stesso mondo, stessa foglia) | A |
| M34 | Simulazioni fermate a mazzo 4 con risolutore esatto pesato su 8 mondi | A |
| M35 | Ricerca con la storia: l'avversario nell'albero sceglie sapendo le carte che ho giocato (stesse sue informazioni) | A |
| M36 | Nodi dell'avversario indicizzati per quello che vede lui (non per la carta del mondo) | A |
| M37 | Nodi miei indicizzati per quello che vedo io anche più in basso (ISMCTS a un solo osservatore, vero) | A |
| M38 | Bonus di esplorazione diverso per i nodi miei (0,7) e dell'avversario (1,0) | A |
| M39 | Nodi miei 0,5 e avversario 0,9 | A |
| M40 | Esplorazione che cala con la profondità (0,7 alla radice, 0,4 dal terzo livello) | A |
| M41 | Esplorazione che cresce con la profondità (0,5 alla radice, 0,9 sotto) | A |
| M42 | Prima espansione delle carte nell'ordine della politica (le mai provate in ordine di preferenza, senza bonus) | A |
| M43 | Prima espansione nell'ordine del bot umano per i nodi avversari | U |
| M44 | Valore iniziale dei nodi nuovi = valore del padre (first play urgency) | A |
| M45 | First play urgency a 0,6 | A |
| M46 | Scelta finale per visite + valore (la carta più visitata salvo una con valore molto più alto e almeno metà visite) | A |
| M47 | Scelta finale per limite inferiore di confidenza | A |
| M48 | Scelta finale per valore robusto: media meno mezza deviazione | A |
| M49 | Controllo di sicurezza: se la carta scelta regala un carico e un'altra carta ha valore entro 1%, gioca l'altra | R |
| M50 | Controllo di sicurezza: mai giocare l'asso di briscola a mazzo pieno se un'altra carta è entro 2% | R |
| M51 | Controllo errori grossolani: rigioca la ricerca con un altro seme se la carta scelta ha valore 10% sotto la seconda | A |
| M52 | Doppia ricerca solo nelle mosse da più di 15 punti in gioco | A |
| M53 | Rimescolata dei mondi a metà ricerca con nuove 1.000 mani | A |
| M54 | Deduzione con il bot umano solo a mazzo ≥ 20, rete dopo | U |
| M55 | Deduzione con la rete a mazzo ≥ 20, bot umano dopo | U |
| M56 | Modello avversario umano nell'albero solo a mazzo ≤ 10 | U |
| M57 | Modello avversario umano solo a mazzo ≥ 20 | U |
| M58 | Bot umano con le preferenze per persona: miscela di 3 tipi (prudente, medio, spavaldo) stimati raggruppando i 12 giocatori | U |
| M59 | M58 con riconoscimento del tipo in partita | U |
| M60 | Riconoscimento della persona dalle prime prese (carica o liscia, taglia o no), con soglie dalle partite vere | U |
| M61 | Riconoscimento del motore avversario: se gioca come la rete per 8 carte su 10, deduzione a temperatura 0,5 | A |
| M62 | Se gioca come la rete meno di 5 volte su 10, deduzione a temperatura 2 | A |
| M63 | Sfruttamento leggero dei tagli umani: nei mondi l'avversario taglia un liscio con probabilità del bot umano | U |
| M64 | Sfruttamento dei carichi umani: l'avversario carica come il bot umano solo quando apre | U |
| M65 | Sfruttamento solo quando risponde | U |
| M66 | Simulazioni dove l'avversario "liscia" come una persona (probabilità S26 misurata sulle partite vere) | U |
| M67 | Massima che pesa le persone con le statistiche delle 100 partite (taglio 41%, carico 9,7%) come prior della deduzione | U |
| M68 | Prior della deduzione con le mani iniziali più frequenti nelle partite vere (nessuna informazione: verifica che non cambi) | U |
| M69 | Iterazioni distribuite contro persone: meno all'inizio (le persone sbagliano dopo) | U |
| M70 | Più iterazioni a fine mazzo contro persone | U |
| M71 | Massima che prova a vincere largo contro persone (più peso ai punti quando è avanti) | U |
| M72 | Massima prudente contro motori (meno peso ai punti) e normale contro persone, con riconoscimento | U |
| M73 | Apertura con "prova": la prima carta liscia di un seme per vedere la risposta, poi deduzione più forte | R |
| M74 | Rumore sulla prima mossa (scelta fra le quasi uguali a caso) per non essere prevedibile | A |
| M75 | Rumore sulle aperture lungo tutta la partita (entro 1%) | A |
| M76 | Strategia mista a tre carte nelle aperture equivalenti, regolata per non svelare la mano | A |
| M77 | Deduzione dell'avversario su di me: preferisci la carta che lascia la mia mano più incerta per lui (a parità) | A |
| M78 | M77 solo con briscole in mano | A |
| M79 | Massima a mazzo vuoto con risolutore che cerca anche il massimo dei punti a vittoria certa | A |
| M80 | A vittoria certa, gioca per i punti; a sconfitta certa, gioca per i punti | A |
| M81 | A vittoria certa (61 raggiunti nella ricerca in tutti i mondi) gioca la carta più povera | R |
| M82 | Con 61 già fatti, gioca per i punti senza ricerca (risparmio tempo, stesso esito) | A |
| M83 | Rete di politica riallenata sulle partite di Massima 160.000 (deduzione più precisa contro motori forti) | A |
| M84 | Rete di politica riallenata su partite miste Massima e bot umano | U |
| M85 | Rete di politica riallenata con le decisioni vere delle persone come 10% dei dati | U |
| M86 | Deduzione con due reti a seconda della fase: inizio, metà, fine | A |
| M87 | Deduzione con una rete per aperture e una per risposte | A |
| M88 | Deduzione che usa le carte "probabilmente non in mano" (non giocate quando sarebbero state ottime) con regola manuale | A |
| M89 | Deduzione con limite di fiducia: nessuna mano oltre 10 volte la media | A |
| M90 | Deduzione con limite 50 volte la media | A |
| M91 | Deduzione con le ultime 6 mosse avversarie soltanto | A |
| M92 | Deduzione con le ultime 12 mosse avversarie soltanto | A |
| M93 | Pre-calcolo dell'apertura: tabella delle prime mosse per le mani più comuni, iterazioni risparmiate dopo | A |
| M94 | Tabella delle prime risposte | A |
| M95 | Stop della ricerca quando la migliore non può essere superata con le iterazioni rimaste | A |
| M96 | M95 con margine 10% | A |
| M97 | Iterazioni del finale (mazzo ≤ 8) risolte esatte con 3.000 mondi invece dell'ISMCTS | K |
| M98 | Finale esatto con 5.000 mondi da mazzo ≤ 6 | K |
| M99 | Albero a più fasi: prima 2.000 iterazioni con avversario umano, poi 18.000 normali (la prima fase orienta l'esplorazione) | U |
| M100 | Il migliore fra M1-M99 con i suoi due compagni migliori (combinazione finale, scelta in fase 5) | K |

## Note

- M97 e M98 ricordano prefin (già provato a 2.000 e 4.000 mondi con risultato nullo): restano
  perché usano più mondi del provato; se in fase 5 risultano uguali a prefin si considerano doppioni.
- M68 è un controllo più che idee: serve a verificare che l'informazione delle persone
  non introduca errori.
- Le idee con le reti (B97, B98, M83-M87) richiedono partite di allenamento: si fanno dopo le altre.
