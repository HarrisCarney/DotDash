/**
 * A yes or no that only changes once it has been different for a few readings in a row, so one odd reading does not
 * move the whole dashboard about. The first reading counts at once.
 */
export const steady = (toYes: number, toNo: number) => {
  let now: boolean | null = null;
  let against = 0;
  return (reading: boolean): boolean => {
    if (now === null) now = reading;
    against = reading === now ? 0 : against + 1;
    if (against >= (now ? toNo : toYes)) {
      now = reading;
      against = 0;
    }
    return now;
  };
};
