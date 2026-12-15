# 2. Effacer avec SecMet installé sur un poste

Pour effacer des disques **branchés sur un poste d'atelier** (en interne ou par adaptateur USB). SecMet doit déjà être installé sur ce poste.

## Effacer

1. **Lancez SecMet** depuis le menu. Entrez le mot de passe administrateur du poste.
2. **Branchez les disques**, puis cliquez **Rafraîchir**.
3. **Cochez** les disques à effacer. Vérifiez le modèle et le numéro de série affichés.
4. Cliquez **Lancer la suppression sécurisée**. Relisez le récapitulatif, puis **Oui**.
5. **Attendez.** Chaque disque finit avec un état :

| État | Signification | Que faire |
|---|---|---|
| **TERMINÉ** | Effacé et vérifié | Rien |
| **ÉCHEC** | Pas effacé, mais récupérable | Lisez la consigne, puis **Relancer les échoués** |
| **À DÉTRUIRE** | Aucun effacement logiciel possible | Mettez le disque de côté pour la destruction physique |

Ne débranchez jamais un disque pendant son effacement.

## Obtenir le certificat

1. Quand tous les disques sont terminés, cliquez **Générer le PDF**.
2. Entrez le **nom de l'opérateur**, choisissez **Une page par disque** ou **Certificat groupé (lot)**, puis validez.
3. Cliquez **Ouvrir le dossier** : le PDF et ses fichiers de preuve sont dans `Documents/SecMet-Certificats`.

Remettez au client le PDF **et** le fichier `.json` qui l'accompagne : le `.json` est la preuve signée.

## Avant de lancer : les cas particuliers

| Ce que vous voyez | Que faire |
|---|---|
| Disque **INDISPONIBLE** | Lisez le motif sous son nom (souvent « monté » ou « disque système »). Le disque système du poste n'est jamais effaçable. |
| Disque **GELÉ** | Cliquez **Dégeler**, puis **Mettre en veille**. Réveillez le poste avec le bouton d'alimentation, puis cliquez **Rafraîchir**. |
| Disque **VERROUILLÉ** | Mot de passe connu : **Déverrouiller**. Sinon : **Marquer à détruire**. |
| « zone cachée, retirée au lancement » sous un disque | Rien à faire : SecMet la retire en lançant l'effacement (le disque se reconnecte quelques secondes). |
