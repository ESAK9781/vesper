# Licensing & Distribution Notes for Biblical Materials

This project separates **Public Domain / Openly Licensed** texts (which may be bundled or mirrored directly in this GitHub repository for long-term resilience against link rot) from **Copyrighted Free-Online** resources (which are fetched dynamically on demand and cached locally on the user's device only).

## Bundled / Repo-Mirrorable (Public Domain & CC0)

| Resource | ID | Language | License |
|---|---|---|---|
| Berean Standard Bible | `BSB` | English (`eng`) | CC0 1.0 / Public Domain |
| World English Bible | `ENGWEBP` | English (`eng`) | Public Domain |
| King James Version (1769) | `eng_kjv` | English (`eng`) | Public Domain |
| German Luther Bible (1912) | `deu_l12` | German (`deu`) | Public Domain |
| German Unrevised Elberfelder (1905) | `deu_elo` | German (`deu`) | Public Domain |
| Clementine Vulgate (1598) | `lat_clv` | Latin (`lat`) | Public Domain |
| Matthew Henry's Commentary | `matthew-henry` | English (`eng`) | Public Domain |
| Adam Clarke's Commentary | `adam-clarke` | English (`eng`) | Public Domain |
| Jamieson-Fausset-Brown Commentary | `jamieson-fausset-brown` | English (`eng`) | Public Domain |
| John Gill's Exposition | `john-gill` | English (`eng`) | Public Domain |
| Thomas Aquinas — Catena Aurea | `catena` | English (`eng`) | Public Domain |
| Traditional prayers, creeds, canticles and hymns (`data/prayers/library.txt`) | `prayers` | `eng`, `deu`, `lat`, `grc` | Public Domain; sources below |

### The prayer library

Every prayer is copied from a book whose text is in the public domain: published before 1930, or never under copyright as with the 1928 Book of Common Prayer. The file names the source of each one. Modern wordings that are still protected (ICEL, ELLC, the *Catechism of the Catholic Church*) are left out, and so is any prayer whose text or rights could not be confirmed.

The words follow the source. Only mistakes of scanning were put right, page headings and rubrics left out, line and paragraph breaks set for the screen, *N.* replaced or left out, and the Hail Mary printed in full in the Angelus. Latin is spelt with `i` for `j` and `ae` for `æ`.

| Source | Where | Texts |
|---|---|---|
| Traditional text | the forms already shipped with Vesper; Book of Common Prayer, Luther's catechism, Latin liturgy | 17 |
| Book of Common Prayer (1662) | Project Gutenberg 29622, English Order | 73 |
| Book of Common Prayer (1928) | Episcopal Church, United States; justus.anglican.org; in the public domain from its publication | 53 |
| A Catechism of Christian Doctrine, No. 2 (Baltimore Catechism) | Project Gutenberg 14552 | 8 |
| General Catholic Devotions | Project Gutenberg 33676 | 10 |
| The Prayer-Book for Religious, F. X. Lasance (1904) | Internet Archive, prayerbookreligi00lasauoft | 4 |
| A Manual of Catholic Piety, W. Gahan | Project Gutenberg 62988 | 1 |
| Our Monthly Devotions, A. A. Lings | Project Gutenberg 50739 | 3 |
| A Manual of Prayers for the Use of the Catholic Laity (1888) | Internet Archive, AManualOfPrayersCatholicLaity | 5 |
| The St. Gregory Hymnal | Project Gutenberg 23673 | 1 |
| Service Book of the Holy Orthodox-Catholic Apostolic Church, I. F. Hapgood (1906) | Internet Archive, cu31924029363128 | 16 |
| A Chain of Prayer across the Ages, S. F. Fox (1913) | Internet Archive, chainofprayeracr00foxsuoft | 45 |
| The Works of Samuel Johnson, vol. 9 | Project Gutenberg 80007 | 2 |
| Prayers Written at Vailima, R. L. Stevenson | Project Gutenberg 616 | 4 |
| The Confessions of St. Augustine, tr. E. B. Pusey | Project Gutenberg 3296 | 2 |
| The Imitation of Christ, tr. W. Benham | Project Gutenberg 1653 | 1 |
| Life of St. Francis of Assisi, P. Sabatier (1894) | Project Gutenberg 18787 | 1 |
| Prayers Ancient and Modern, M. W. Tileston | Internet Archive, PrayersAncientAndModern | 1 |
| Selections from Ancient Irish Poetry, K. Meyer (1911) | Project Gutenberg 32030 | 2 |
| Carmina Gadelica, vol. 1, A. Carmichael (1900) | Internet Archive, carminagadelicah01carm_0 | 6 |
| Concordia Triglotta (1921) | Small Catechism, bookofconcord.org | 4 |
| Common Service Book of the Lutheran Church (1919) | Internet Archive, commonserviceboo00unit | 8 |
| King James Version | the text also used for reading | 15 |
| Byzantine text | from the Free Use Bible API | 3 |
| Breviary, Missal and Raccolta | Traditional Latin liturgy, as given at preces-latinae.org | 28 |
| Hymni Ecclesiae, J. H. Newman | Project Gutenberg 34733 | 1 |
| Clementine Vulgate | public domain | 4 |
| Lutherbibel 1912 | public domain | 11 |
| Der Kleine Katechismus Dr. Martin Luthers (1895) | Internet Archive, drmartinluthersk00luth_0, read from the page images | 5 |

To add a prayer, copy it from such a source, name the source in the file, and compare the two again. Never write one down from memory.

## Dynamically Fetched Only (NOT Bundled in Repo)

| Resource | Source | Reason |
|---|---|---|
| David Guzik's Enduring Word Commentary | `https://enduringword.com` | Copyright © David Guzik / Enduring Word. Free to read online; fetched live on demand and cached locally for personal study only. |
