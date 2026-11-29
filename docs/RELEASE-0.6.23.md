# BrisMaster 0.6.23

- Le zone manuali vincolano l’attribuzione di briscola, mano e carte giocate, anche durante la ricostruzione.
- Il rilevatore cerca contorni aggiuntivi quando le carte sono piccole o il tavolo è chiaro.
- Il recupero usa le letture precedenti, le pescate e le prese successive quando permettono una sola sequenza compatibile.
- Il registro viene rigiocato per controllare turni, prese e punti. Uno storico incompleto conserva i punti correnti senza assegnare un vincitore. Le correzioni vengono salvate in modo atomico.
- Il banco ha chiuso correttamente 16 dei 24 replay di sviluppo e tutti e quattro i replay di riserva. I casi con carte assenti o ambigue restano soggetti a verifica.

**Windows.** Scarica `BrisMaster-Setup.exe` per l’installazione o `BrisMaster.exe` per la versione portatile.
