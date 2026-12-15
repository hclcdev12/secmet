# 4. Récupérer les certificats de la clé

## Étapes

1. Branchez la clé SecMet sur un PC de bureau, Windows ou Linux. **Ne démarrez pas** sur la clé.
2. Ouvrez le lecteur **SECMET-EXP**.
   - Windows propose de **formater** un lecteur ? **Annuler**, toujours.
3. Copiez le dossier voulu sur le PC ou sur le partage :
   - **un lot** : le dossier qui porte son nom, `L-…` ;
   - **un appareil sans lot** : le dossier qui porte le nom de la session, `SEC-…`.
4. Éjectez la clé, puis débranchez-la.

## Contenu d'un dossier de lot

| Dossier | Contenu |
|---|---|
| `groupe/` | Le **certificat groupé** (PDF) du lot |
| `certificats/` | Un PDF par appareil, nommé avec son numéro de série |
| `preuves/` | Les preuves signées et la clé publique |

Remettez au client **le dossier complet**, pas seulement le PDF. Les preuves permettent de vérifier que rien n'a été modifié.

Mission faite avec plusieurs clés : ne remettez pas les lots un par un, regroupez-les d'abord (fiche 5, [Regrouper les lots de plusieurs clés](5_Regrouper_plusieurs_cles.md)).

## Faire de la place sur la clé

Une fois les certificats remis et sauvegardés : démarrez sur la clé, ouvrez les **Réglages** (engrenage), puis **Nettoyer la clé…**.

## En cas de problème

| Problème | Que faire |
|---|---|
| Le dossier du lot n'est pas sur SECMET-EXP | Le lot n'a pas été clôturé. Démarrez sur la clé, puis **Clôturer**. |
| Lot clôturé, mais toujours absent | Démarrez sur la clé, **Réglages** → **Recopier les lots clôturés sur la partition d'export**. |
