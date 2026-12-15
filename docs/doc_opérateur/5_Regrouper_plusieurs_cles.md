# 5. Regrouper les lots de plusieurs clés (SecMet Regroupement)

Quand une même mission est faite avec **plusieurs clés SecMet**, chaque clé produit son propre lot. **SecMet Regroupement** les réunit en **un seul livrable** pour le client.

## Avant de commencer

- Sur **chaque** clé, le lot de la mission est **clôturé** (fiche 3).
- Les lots ont tous été ouverts avec **la même référence client** (fiche 3, « Préparer un regroupement »).
- Le programme **SecMet Regroupement**, sur la page de téléchargement de SecMet :
  - Windows : `secmet-consolidate_<version>_x86_64.exe`
  - Linux : `secmet-consolidate_<version>_x86_64.AppImage`

## Étapes

1. **Lancez SecMet Regroupement** sur un PC de bureau.
2. **Branchez les clés**, toutes ensemble ou une par une.
3. **1. Lots à regrouper** : cliquez **Ajouter des dossiers…**, puis choisissez le lecteur **SECMET-EXP** de chaque clé. Vous pouvez aussi choisir un dossier de lot `L-…` déjà copié sur le PC.
   - Choisir SECMET-EXP prend **tous** les lots de la clé. Si la clé contient aussi les lots d'une autre mission, choisissez seulement les dossiers `L-…` de cette mission, ou retirez les autres avec **Retirer**.
4. **2. Bilan** : lisez-le.
   - En **rouge** : un dossier **refusé**. Il ne sera pas dans le livrable (voir le tableau ci-dessous).
   - En **orange** : un **avertissement** à lire. Le regroupement reste possible.
   - **Machines par numéro de série** : comparez avec votre inventaire. Un appareil absent de la liste n'a pas été traité.
5. **3. Regrouper** : choisissez la **langue du PDF**, puis cliquez **Regrouper**.
6. Cliquez **Ouvrir le dossier**. Le livrable est un dossier `R-…`, dans `Documents/SecMet-Regroupements`.

**Remettez au client le dossier `R-…` complet**, pas seulement le PDF : il contient les preuves de chaque lot.

## Ce qu'il faut savoir

- Un appareil effacé sur deux clés n'est compté **qu'une fois**, avec son dernier succès. Il apparaît dans « Disques repassés ».
- Ajouter deux fois le même lot ne pose pas de problème : il n'est compté qu'une fois.

## Dossier refusé (rouge) ou avertissement (orange)

| Message | Que faire |
|---|---|
| « aucun manifeste de lot » ou « lot non clôturé » | Démarrez sur la clé, puis **Clôturer** le lot. Ajoutez ensuite à nouveau le dossier. |
| « certificat manquant » ou « signé par une autre clé » | Le dossier du lot a été modifié, ou copié en partie. Reprenez-le directement sur la clé (SECMET-EXP). |
| « références client différentes » | Vérifiez que tous ces lots sont bien de la même mission. Si c'est le cas, vous pouvez regrouper. |
| « aucune référence client » | Rien ne prouve que les lots vont ensemble : vérifiez-le vous-même avant de regrouper. |
| « clé de signature inconnue » | Normal si ce PC ne connaît pas encore vos clés. Signalez-le à votre responsable. |
| « ces lots ont déjà été regroupés ici » | Le livrable existe déjà dans le dossier de destination. |
